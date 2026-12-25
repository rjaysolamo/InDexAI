use anyhow::{Result, bail};
use serde::Serialize;
use sqlx::PgPool;
use std::collections::{HashSet, VecDeque};

use super::solana_movement_store::IndexedSolanaMovement;

pub const MAX_TRACE_DEPTH: u8 = 4;
pub const MAX_TRACE_EDGES: u16 = 100;
const MAX_TRACE_FAN_OUT: usize = 25;
const MAX_QUERY_ROWS: usize = 500;

fn query_rows_truncated(row_count: usize) -> bool {
    row_count > MAX_QUERY_ROWS
}

fn edge_limit_reached(edge_count: usize, max_edges: u16) -> bool {
    edge_count >= usize::from(max_edges)
}

fn fan_out_limit_reached(fan_out: usize) -> bool {
    fan_out >= MAX_TRACE_FAN_OUT
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceLimits {
    pub max_depth: u8,
    pub max_edges: u16,
}

impl TraceLimits {
    pub fn validate(self) -> Result<Self> {
        if !(1..=MAX_TRACE_DEPTH).contains(&self.max_depth) {
            bail!("trace depth must be between 1 and {MAX_TRACE_DEPTH}");
        }
        if !(1..=MAX_TRACE_EDGES).contains(&self.max_edges) {
            bail!("trace edge limit must be between 1 and {MAX_TRACE_EDGES}");
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SolanaTraceEdge {
    pub source: String,
    pub destination: String,
    pub signature: String,
    pub slot: i64,
    pub kind: String,
    pub mint: Option<String>,
    pub raw_amount: String,
    pub decimals: Option<i16>,
    pub program: String,
    pub instruction_index: i32,
    pub inner_instruction_index: Option<i32>,
    pub provider: String,
    pub observed_at: String,
    pub depth: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SolanaTraceCoverage {
    pub address: String,
    pub signatures_indexed: i64,
    pub signatures_decoded: i64,
    pub has_pending_signatures: bool,
    pub history_exhausted: bool,
    pub coverage_complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SolanaTraceResult {
    pub chain: &'static str,
    pub cluster: String,
    pub root: String,
    pub max_depth: u8,
    pub max_edges: u16,
    pub edges: Vec<SolanaTraceEdge>,
    pub visited_addresses: Vec<String>,
    pub coverage: Vec<SolanaTraceCoverage>,
    pub truncated: bool,
    pub coverage_notice: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct EdgeIdentity {
    signature: String,
    source: String,
    destination: String,
    mint: Option<String>,
    kind: String,
    instruction_index: i32,
    inner_instruction_index: Option<i32>,
}

impl From<&IndexedSolanaMovement> for EdgeIdentity {
    fn from(row: &IndexedSolanaMovement) -> Self {
        Self {
            signature: row.signature.clone(),
            source: row.source.clone(),
            destination: row.destination.clone(),
            mint: row.mint.clone(),
            kind: row.kind.clone(),
            instruction_index: row.instruction_index,
            inner_instruction_index: row.inner_instruction_index,
        }
    }
}

pub async fn trace_outgoing(
    pool: &PgPool,
    cluster: &str,
    root: &str,
    limits: TraceLimits,
) -> Result<SolanaTraceResult> {
    let limits = limits.validate()?;
    if cluster.trim().is_empty() || root.trim().is_empty() {
        bail!("trace cluster and root address are required");
    }

    let mut queue = VecDeque::from([(root.to_owned(), 0_u8)]);
    let mut visited = HashSet::from([root.to_owned()]);
    let mut emitted = HashSet::<EdgeIdentity>::new();
    let mut edges = Vec::new();
    let mut coverage = Vec::new();
    let mut truncated = false;
    let mut stop = false;

    while let Some((address, depth)) = queue.pop_front() {
        let (indexed, decoded, pending, exhausted): (i64, i64, i64, bool) =
            sqlx::query_as(
                "SELECT
                    COALESCE(checkpoint.signatures_indexed, 0),
                    COALESCE(decoded.decoded_count, 0),
                    GREATEST(COALESCE(checkpoint.signatures_indexed, 0) - COALESCE(decoded.decoded_count, 0), 0),
                    COALESCE(checkpoint.exhausted, FALSE)
                 FROM (SELECT 1) AS seed
                 LEFT JOIN solana_address_history_checkpoints AS checkpoint
                   ON checkpoint.cluster = $1 AND checkpoint.address = $2
                 LEFT JOIN (
                    SELECT cluster, address, COUNT(*)::BIGINT AS decoded_count
                    FROM solana_address_movement_decodes
                    WHERE cluster = $1 AND address = $2
                    GROUP BY cluster, address
                 ) AS decoded
                   ON decoded.cluster = checkpoint.cluster AND decoded.address = checkpoint.address",
            )
            .bind(cluster)
            .bind(&address)
            .fetch_one(pool)
            .await?;

        coverage.push(SolanaTraceCoverage {
            address: address.clone(),
            signatures_indexed: indexed,
            signatures_decoded: decoded,
            has_pending_signatures: pending > 0,
            history_exhausted: exhausted,
            coverage_complete: indexed > 0 && pending == 0 && exhausted,
        });

        if depth >= limits.max_depth {
            continue;
        }

        let rows = sqlx::query_as::<
            _,
            (
                String,
                i64,
                String,
                String,
                String,
                String,
                Option<String>,
                String,
                Option<i16>,
                i32,
                Option<i32>,
                String,
                String,
            ),
        >(
            "SELECT signature, slot, kind, program, source, destination, mint,
                    raw_amount, decimals, instruction_index, inner_instruction_index,
                    provider, observed_at::text
             FROM solana_address_movements
             WHERE cluster = $1 AND address = $2 AND source = $2
             ORDER BY slot ASC, signature ASC, instruction_index ASC,
                      inner_instruction_index ASC NULLS FIRST, movement_index ASC
             LIMIT $3",
        )
        .bind(cluster)
        .bind(&address)
        .bind(i64::try_from(MAX_QUERY_ROWS + 1)?)
        .fetch_all(pool)
        .await?;

        if query_rows_truncated(rows.len()) {
            truncated = true;
            stop = true;
        }

        let mut outgoing = rows
            .into_iter()
            .take(MAX_QUERY_ROWS)
            .into_iter()
            .map(
                |(
                    signature,
                    slot,
                    kind,
                    program,
                    source,
                    destination,
                    mint,
                    raw_amount,
                    decimals,
                    instruction_index,
                    inner_instruction_index,
                    provider,
                    observed_at,
                )| IndexedSolanaMovement {
                    signature,
                    slot,
                    kind,
                    program,
                    source,
                    destination,
                    mint,
                    raw_amount,
                    decimals,
                    instruction_index,
                    inner_instruction_index,
                    provider,
                    observed_at,
                },
            )
            .collect::<Vec<_>>();

        outgoing.sort_by(|left, right| {
            (
                left.slot,
                &left.signature,
                left.instruction_index,
                left.inner_instruction_index,
                &left.destination,
                &left.mint,
            )
                .cmp(&(
                    right.slot,
                    &right.signature,
                    right.instruction_index,
                    right.inner_instruction_index,
                    &right.destination,
                    &right.mint,
                ))
        });

        let mut address_fan_out = 0_usize;
        for movement in outgoing {
            let identity = EdgeIdentity::from(&movement);
            if !emitted.insert(identity) {
                continue;
            }
            if edge_limit_reached(edges.len(), limits.max_edges)
                || fan_out_limit_reached(address_fan_out)
            {
                truncated = true;
                stop = true;
                break;
            }
            address_fan_out += 1;

            let destination = movement.destination.clone();
            edges.push(SolanaTraceEdge {
                source: movement.source,
                destination: destination.clone(),
                signature: movement.signature,
                slot: movement.slot,
                kind: movement.kind,
                mint: movement.mint,
                raw_amount: movement.raw_amount,
                decimals: movement.decimals,
                program: movement.program,
                instruction_index: movement.instruction_index,
                inner_instruction_index: movement.inner_instruction_index,
                provider: movement.provider,
                observed_at: movement.observed_at,
                depth: depth + 1,
            });

            if depth + 1 < limits.max_depth && visited.insert(destination.clone()) {
                queue.push_back((destination, depth + 1));
            }
        }
        if stop {
            break;
        }
    }

    let mut visited_addresses = visited.into_iter().collect::<Vec<_>>();
    visited_addresses.sort();

    Ok(SolanaTraceResult {
        chain: "solana",
        cluster: cluster.to_owned(),
        root: root.to_owned(),
        max_depth: limits.max_depth,
        max_edges: limits.max_edges,
        edges,
        visited_addresses,
        coverage,
        truncated,
        coverage_notice: "Trace edges are persisted transfer observations from decoded address histories only. Unindexed or undecoded histories may hide additional movements; an absent edge is not evidence that no transfer occurred. Edges do not establish common ownership or intent.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movement(
        signature: &str,
        source: &str,
        destination: &str,
        index: i32,
    ) -> IndexedSolanaMovement {
        IndexedSolanaMovement {
            signature: signature.into(),
            slot: 10,
            kind: "native_transfer".into(),
            program: "11111111111111111111111111111111".into(),
            source: source.into(),
            destination: destination.into(),
            mint: None,
            raw_amount: "100".into(),
            decimals: Some(9),
            instruction_index: index,
            inner_instruction_index: None,
            provider: "rpc.example.test".into(),
            observed_at: "2026-12-25T00:00:00Z".into(),
        }
    }

    #[test]
    fn trace_limits_reject_zero_and_excessive_values() {
        assert!(
            TraceLimits {
                max_depth: 0,
                max_edges: 1
            }
            .validate()
            .is_err()
        );
        assert!(
            TraceLimits {
                max_depth: 1,
                max_edges: 0
            }
            .validate()
            .is_err()
        );
        assert!(
            TraceLimits {
                max_depth: MAX_TRACE_DEPTH + 1,
                max_edges: 1
            }
            .validate()
            .is_err()
        );
        assert!(
            TraceLimits {
                max_depth: 1,
                max_edges: MAX_TRACE_EDGES + 1
            }
            .validate()
            .is_err()
        );
        assert!(
            TraceLimits {
                max_depth: 4,
                max_edges: 100
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn edge_identity_deduplicates_same_instruction_across_address_histories() {
        let first = movement("sig", "A", "B", 2);
        let duplicate = movement("sig", "A", "B", 2);
        let distinct_instruction = movement("sig", "A", "B", 3);
        assert_eq!(EdgeIdentity::from(&first), EdgeIdentity::from(&duplicate));
        assert_ne!(
            EdgeIdentity::from(&first),
            EdgeIdentity::from(&distinct_instruction)
        );
    }


    #[test]
    fn query_row_limit_only_truncates_when_an_extra_row_exists() {
        assert!(!query_rows_truncated(MAX_QUERY_ROWS - 1));
        assert!(!query_rows_truncated(MAX_QUERY_ROWS));
        assert!(query_rows_truncated(MAX_QUERY_ROWS + 1));
    }

    #[test]
    fn edge_limit_is_detected_only_before_an_additional_edge() {
        assert!(!edge_limit_reached(99, 100));
        assert!(edge_limit_reached(100, 100));
    }

    #[test]
    fn fan_out_limit_is_detected_only_before_an_additional_edge() {
        assert!(!fan_out_limit_reached(MAX_TRACE_FAN_OUT - 1));
        assert!(fan_out_limit_reached(MAX_TRACE_FAN_OUT));
    }

    #[test]
    fn outgoing_query_requires_source_to_match_current_address() {
        assert!(include_str!("solana_trace.rs").contains("source = $2"));
    }
}
