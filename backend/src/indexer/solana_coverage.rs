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
    pub indexed_addresses: i64,
    pub indexed_signatures: i64,
    pub active_address_histories: i64,
    pub exhausted_address_histories: i64,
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
        indexed_addresses,
        indexed_signatures,
        active_address_histories,
        exhausted_address_histories,
    ) = sqlx::query_as::<_, (i64, i64, i64, Option<i64>, Option<i64>, i64, i64, String, i64, i64, i64, i64)>(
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
            NOW()::text,
            (SELECT COUNT(*) FROM solana_address_history_checkpoints WHERE cluster = $1),
            (SELECT COALESCE(SUM(signatures_indexed), 0)::BIGINT FROM solana_address_history_checkpoints WHERE cluster = $1),
            (SELECT COUNT(*) FROM solana_address_history_checkpoints WHERE cluster = $1 AND exhausted = FALSE),
            (SELECT COUNT(*) FROM solana_address_history_checkpoints WHERE cluster = $1 AND exhausted = TRUE)",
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
        scope: "persisted_transaction_and_address_history",
        completeness: "partial",
        history_complete: false,
        finalized_observations,
        indexed_addresses,
        indexed_signatures,
        active_address_histories,
        exhausted_address_histories,
        canonical_observations,
        orphaned_observations,
        observed_slot_range: earliest_slot
            .zip(latest_slot)
            .map(|(earliest, latest)| SlotRange { earliest, latest }),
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
            "Address-history checkpoints are scoped to individual addresses and are returned by the address-history API; they are not a single cluster-wide cursor.",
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

    #[tokio::test]
    async fn report_counts_sparse_observations_and_gaps_without_claiming_completeness() {
        let Ok(database_url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect(&database_url)
            .await
            .unwrap();
        let mut connection = pool.acquire().await.unwrap();
        sqlx::query("SELECT pg_advisory_lock(712345678901)")
            .execute(&mut *connection)
            .await
            .unwrap();

        for migration in [
            include_str!("../../migrations/0001_solana_observations.sql"),
            include_str!("../../migrations/0002_solana_metadata_gaps.sql"),
            include_str!("../../migrations/0003_solana_malformed_metadata_gaps.sql"),
            include_str!("../../migrations/0004_solana_recovered_metadata.sql"),
            include_str!("../../migrations/0005_solana_address_history.sql"),
        ] {
            sqlx::raw_sql(migration).execute(&pool).await.unwrap();
        }

        let suffix = std::process::id().to_string();
        let history_address = format!("coverage-address-{suffix}");
        sqlx::query(
            "INSERT INTO solana_address_history_checkpoints
             (cluster, address, provider, next_before, pages_indexed, signatures_indexed, exhausted, last_indexed_at)
             VALUES ('devnet', $1, 'rpc.example.test', 'coverage-cursor', 2, 7, FALSE, NOW())",
        )
        .bind(&history_address)
        .execute(&pool)
        .await
        .unwrap();
        for (signature, slot, commitment, status) in [
            (
                format!("coverage-a-{suffix}"),
                100_i64,
                "finalized",
                "canonical",
            ),
            (
                format!("coverage-b-{suffix}"),
                110_i64,
                "finalized",
                "canonical",
            ),
            (
                format!("coverage-c-{suffix}"),
                105_i64,
                "confirmed",
                "orphaned",
            ),
        ] {
            sqlx::query(
                "INSERT INTO solana_observations
                 (cluster, signature, slot, blockhash, provider, commitment, status,
                  finalized_at, orphaned_at)
                 VALUES ('devnet', $1, $2, $3, 'rpc.example.test', $4, $5,
                         CASE WHEN $4 = 'finalized' THEN NOW() ELSE NULL END,
                         CASE WHEN $5 = 'orphaned' THEN NOW() ELSE NULL END)",
            )
            .bind(signature)
            .bind(slot)
            .bind(format!("block-{slot}-{suffix}"))
            .bind(commitment)
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
        }

        let unresolved_signature = format!("coverage-gap-open-{suffix}");
        let resolved_signature = format!("coverage-gap-closed-{suffix}");
        sqlx::query(
            "INSERT INTO solana_metadata_gaps
             (cluster, signature, provider, status, retryable, last_http_status)
             VALUES ('devnet', $1, 'rpc.example.test', 'missing', TRUE, 404)",
        )
        .bind(&unresolved_signature)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO solana_metadata_gaps
             (cluster, signature, provider, status, retryable, last_http_status, resolved_at)
             VALUES ('devnet', $1, 'rpc.example.test', 'pruned', FALSE, 410, NOW())",
        )
        .bind(&resolved_signature)
        .execute(&pool)
        .await
        .unwrap();

        let report = report(&pool, "devnet", "rpc.example.test", true)
            .await
            .unwrap();
        assert_eq!(report.finalized_observations, 2);
        assert_eq!(report.indexed_addresses, 1);
        assert_eq!(report.indexed_signatures, 7);
        assert_eq!(report.active_address_histories, 1);
        assert_eq!(report.exhausted_address_histories, 0);
        assert_eq!(report.canonical_observations, 2);
        assert_eq!(report.orphaned_observations, 1);
        assert_eq!(
            report.observed_slot_range,
            Some(SlotRange {
                earliest: 100,
                latest: 110
            })
        );
        assert_eq!(report.unresolved_metadata_gaps, 1);
        assert_eq!(report.resolved_metadata_gaps, 1);
        assert_eq!(report.completeness, "partial");
        assert!(!report.history_complete);
        assert!(report.pagination_checkpoint.is_none());

        sqlx::query(
            "DELETE FROM solana_address_history_checkpoints WHERE cluster = 'devnet' AND address = $1",
        )
        .bind(&history_address)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "DELETE FROM solana_metadata_gaps WHERE cluster = 'devnet' AND signature LIKE $1",
        )
        .bind(format!("coverage-%-{suffix}"))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "DELETE FROM solana_observations WHERE cluster = 'devnet' AND signature LIKE $1",
        )
        .bind(format!("coverage-%-{suffix}"))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("SELECT pg_advisory_unlock(712345678901)")
            .execute(&mut *connection)
            .await
            .unwrap();
        drop(connection);
        pool.close().await;
    }
}
