use anyhow::{Result, bail};
use serde::Serialize;
use sqlx::PgPool;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SlotRange {
    pub earliest: i64,
    pub latest: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GapCount {
    pub status: String,
    pub resolved: bool,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SolanaCoverageReport {
    pub chain: &'static str,
    pub cluster: String,
    pub provider: String,
    pub provider_configured: bool,
    pub scope: &'static str,
    pub completeness: &'static str,
    pub history_complete: bool,
    pub finalized_observations: i64,
    pub canonical_observations: i64,
    pub orphaned_observations: i64,
    pub observed_slot_range: Option<SlotRange>,
    pub unresolved_metadata_gaps: i64,
    pub resolved_metadata_gaps: i64,
    pub gaps: Vec<GapCount>,
    pub pagination_checkpoint: Option<String>,
    pub limitations: Vec<&'static str>,
    pub generated_at: String,
}

pub fn validate_cluster(cluster: &str) -> Result<()> {
    if !["mainnet-beta", "devnet", "testnet"].contains(&cluster) {
        bail!("unsupported Solana cluster");
    }
    Ok(())
}

/// Summarize persisted lookup observations and metadata gaps without claiming
/// that the sparse observations represent a complete address or slot history.
pub async fn report(
    pool: &PgPool,
    cluster: &str,
    provider: &str,
    provider_configured: bool,
) -> Result<SolanaCoverageReport> {
    validate_cluster(cluster)?;

    let (
        finalized_observations,
        canonical_observations,
        orphaned_observations,
        earliest_slot,
        latest_slot,
        unresolved_metadata_gaps,
        resolved_metadata_gaps,
        generated_at,
    ) = sqlx::query_as::<
        _,
        (i64, i64, i64, Option<i64>, Option<i64>, i64, i64, String),
    >(
        "SELECT
            (SELECT COUNT(*) FROM solana_observations
             WHERE cluster = $1 AND status = 'canonical' AND commitment = 'finalized'),
            (SELECT COUNT(*) FROM solana_observations
             WHERE cluster = $1 AND status = 'canonical'),
            (SELECT COUNT(*) FROM solana_observations
             WHERE cluster = $1 AND status = 'orphaned'),
            (SELECT MIN(slot) FROM solana_observations
             WHERE cluster = $1 AND status = 'canonical' AND commitment = 'finalized'),
            (SELECT MAX(slot) FROM solana_observations
             WHERE cluster = $1 AND status = 'canonical' AND commitment = 'finalized'),
            (SELECT COUNT(*) FROM solana_metadata_gaps
             WHERE cluster = $1 AND resolved_at IS NULL),
            (SELECT COUNT(*) FROM solana_metadata_gaps
             WHERE cluster = $1 AND resolved_at IS NOT NULL),
            NOW()::text",
    )
    .bind(cluster)
    .fetch_one(pool)
    .await?;

    let gap_rows = sqlx::query_as::<_, (String, bool, i64)>(
        "SELECT status, resolved_at IS NOT NULL, COUNT(*)
         FROM solana_metadata_gaps
         WHERE cluster = $1
         GROUP BY status, resolved_at IS NOT NULL
         ORDER BY status, resolved_at IS NOT NULL",
    )
    .bind(cluster)
    .fetch_all(pool)
    .await?;

    Ok(SolanaCoverageReport {
        chain: "solana",
        cluster: cluster.to_owned(),
        provider: provider.to_owned(),
        provider_configured,
        scope: "persisted_transaction_lookups",
        completeness: "partial",
        history_complete: false,
        finalized_observations,
        canonical_observations,
        orphaned_observations,
        observed_slot_range: earliest_slot.zip(latest_slot).map(|(earliest, latest)| {
            SlotRange { earliest, latest }
        }),
        unresolved_metadata_gaps,
        resolved_metadata_gaps,
        gaps: gap_rows
            .into_iter()
            .map(|(status, resolved, count)| GapCount {
                status,
                resolved,
                count,
            })
            .collect(),
        pagination_checkpoint: None,
        limitations: vec![
            "This report summarizes persisted transaction lookups, not continuous address-history indexing.",
            "Observed slot bounds are sparse and do not prove that every slot or signature between them was indexed.",
            "No address-history pagination checkpoint is currently persisted.",
            "Gap counts include only transaction lookups recorded by this application; provider retention and rate limits may hide additional history.",
        ],
        generated_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_supported_clusters_are_accepted() {
        for cluster in ["mainnet-beta", "devnet", "testnet"] {
            assert!(validate_cluster(cluster).is_ok());
        }
        for cluster in ["", "localnet", "Mainnet-beta"] {
            assert!(validate_cluster(cluster).is_err());
        }
    }
}
