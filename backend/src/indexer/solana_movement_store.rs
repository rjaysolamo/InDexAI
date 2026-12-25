use anyhow::{Result, bail};
use serde::Serialize;
use sqlx::PgPool;

use super::solana_movements::{SolanaMovement, SolanaMovementKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMovementDecode {
    pub signature: String,
    pub slot: i64,
    pub succeeded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IndexedSolanaMovement {
    pub signature: String,
    pub slot: i64,
    pub kind: String,
    pub program: String,
    pub source: String,
    pub destination: String,
    pub mint: Option<String>,
    pub raw_amount: String,
    pub decimals: Option<i16>,
    pub instruction_index: i32,
    pub inner_instruction_index: Option<i32>,
    pub provider: String,
    pub observed_at: String,
}

pub async fn pending_decodes(
    pool: &PgPool,
    cluster: &str,
    address: &str,
    limit: u64,
) -> Result<Vec<PendingMovementDecode>> {
    if !(1..=100).contains(&limit) {
        bail!("invalid Solana movement decode batch size");
    }

    let rows = sqlx::query_as::<_, (String, i64, bool)>(
        "SELECT history.signature, history.slot, history.succeeded
         FROM solana_address_history_signatures AS history
         LEFT JOIN solana_address_movement_decodes AS decoded
           ON decoded.cluster = history.cluster
          AND decoded.address = history.address
          AND decoded.signature = history.signature
         WHERE history.cluster = $1
           AND history.address = $2
           AND decoded.signature IS NULL
           AND NOT EXISTS (
             SELECT 1
             FROM solana_metadata_gaps AS gaps
             WHERE gaps.cluster = history.cluster
               AND gaps.signature = history.signature
               AND gaps.resolved_at IS NULL
           )
         ORDER BY history.slot DESC, history.signature DESC
         LIMIT $3",
    )
    .bind(cluster)
    .bind(address)
    .bind(i64::try_from(limit)?)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(signature, slot, succeeded)| PendingMovementDecode {
            signature,
            slot,
            succeeded,
        })
        .collect())
}

/// Addresses with an indexed copy of this signature, ordered deterministically.
pub async fn indexed_addresses_for_signature(
    pool: &PgPool,
    cluster: &str,
    signature: &str,
    limit: u64,
) -> Result<Vec<String>> {
    if cluster.trim().is_empty() || signature.trim().is_empty() || !(1..=100).contains(&limit) {
        bail!("invalid Solana signature recovery scope");
    }

    sqlx::query_scalar::<_, String>(
        "SELECT history.address
         FROM solana_address_history_signatures AS history
         LEFT JOIN solana_address_movement_decodes AS decoded
           ON decoded.cluster = history.cluster
          AND decoded.address = history.address
          AND decoded.signature = history.signature
         WHERE history.cluster = $1
           AND history.signature = $2
           AND decoded.signature IS NULL
         ORDER BY history.address ASC
         LIMIT $3",
    )
    .bind(cluster)
    .bind(signature)
    .bind(i64::try_from(limit)?)
    .fetch_all(pool)
    .await
    .map_err(Into::into)
}

/// Count undecoded signatures currently deferred by an unresolved metadata gap.
pub async fn deferred_decodes(pool: &PgPool, cluster: &str, address: &str) -> Result<i64> {
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*)::BIGINT
         FROM solana_address_history_signatures AS history
         LEFT JOIN solana_address_movement_decodes AS decoded
           ON decoded.cluster = history.cluster
          AND decoded.address = history.address
          AND decoded.signature = history.signature
         WHERE history.cluster = $1
           AND history.address = $2
           AND decoded.signature IS NULL
           AND EXISTS (
             SELECT 1
             FROM solana_metadata_gaps AS gaps
             WHERE gaps.cluster = history.cluster
               AND gaps.signature = history.signature
               AND gaps.resolved_at IS NULL
           )",
    )
    .bind(cluster)
    .bind(address)
    .fetch_one(pool)
    .await?;
    Ok(count)
}

pub async fn persist_decoded(
    pool: &PgPool,
    cluster: &str,
    address: &str,
    signature: &str,
    provider: &str,
    movements: &[SolanaMovement],
) -> Result<bool> {
    if cluster.trim().is_empty()
        || address.trim().is_empty()
        || signature.trim().is_empty()
        || provider.trim().is_empty()
        || movements.iter().any(|movement| {
            movement.signature != signature
                || movement.network != cluster
                || (movement.source != address && movement.destination != address)
                || movement.raw_amount.is_empty()
                || !movement
                    .raw_amount
                    .bytes()
                    .all(|byte| byte.is_ascii_digit())
        })
    {
        bail!("invalid Solana movement decode result");
    }

    let mut tx = pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO solana_address_movement_decodes
         (cluster, address, signature, provider, movement_count)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (cluster, address, signature) DO NOTHING",
    )
    .bind(cluster)
    .bind(address)
    .bind(signature)
    .bind(provider)
    .bind(i32::try_from(movements.len())?)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    if inserted == 0 {
        tx.rollback().await?;
        return Ok(false);
    }

    for (index, movement) in movements.iter().enumerate() {
        let kind = match movement.kind {
            SolanaMovementKind::NativeTransfer => "native_transfer",
            SolanaMovementKind::TokenTransfer => "token_transfer",
        };
        sqlx::query(
            "INSERT INTO solana_address_movements
             (cluster, address, signature, movement_index, slot, kind, program,
              source, destination, mint, raw_amount, decimals, instruction_index,
              inner_instruction_index, provider)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
        )
        .bind(cluster)
        .bind(address)
        .bind(signature)
        .bind(i32::try_from(index)?)
        .bind(i64::try_from(movement.slot)?)
        .bind(kind)
        .bind(&movement.program)
        .bind(&movement.source)
        .bind(&movement.destination)
        .bind(&movement.mint)
        .bind(&movement.raw_amount)
        .bind(movement.decimals.map(i16::from))
        .bind(i32::try_from(movement.instruction_index)?)
        .bind(
            movement
                .inner_instruction_index
                .map(i32::try_from)
                .transpose()?,
        )
        .bind(provider)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(true)
}

pub async fn recent_movements(
    pool: &PgPool,
    cluster: &str,
    address: &str,
    limit: u64,
) -> Result<Vec<IndexedSolanaMovement>> {
    if !(1..=500).contains(&limit) {
        bail!("invalid Solana movement result limit");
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
         WHERE cluster = $1 AND address = $2
         ORDER BY slot DESC, signature DESC, movement_index ASC
         LIMIT $3",
    )
    .bind(cluster)
    .bind(address)
    .bind(i64::try_from(limit)?)
    .fetch_all(pool)
    .await?;

    Ok(rows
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
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    #[tokio::test]
    async fn unresolved_metadata_gap_does_not_starve_later_signatures() {
        let Ok(database_url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect(&database_url)
            .await
            .unwrap();

        let mut lock = pool.acquire().await.unwrap();
        sqlx::query("SELECT pg_advisory_lock(712345678901)")
            .execute(&mut *lock)
            .await
            .unwrap();

        for migration in [
            include_str!("../../migrations/0001_solana_observations.sql"),
            include_str!("../../migrations/0002_solana_metadata_gaps.sql"),
            include_str!("../../migrations/0003_solana_malformed_metadata_gaps.sql"),
            include_str!("../../migrations/0004_solana_recovered_metadata.sql"),
            include_str!("../../migrations/0005_solana_address_history.sql"),
            include_str!("../../migrations/0006_solana_address_movements.sql"),
        ] {
            sqlx::raw_sql(migration).execute(&pool).await.unwrap();
        }

        let suffix = format!("{}-{}", std::process::id(), test_suffix());
        let address = format!("decode-address-{suffix}");
        let blocked_signature = format!("blocked-signature-{suffix}");
        let available_signature = format!("available-signature-{suffix}");

        sqlx::query(
            "INSERT INTO solana_address_history_checkpoints (cluster, address, provider)
             VALUES ('devnet', $1, 'rpc.example.test')",
        )
        .bind(&address)
        .execute(&pool)
        .await
        .unwrap();

        for (signature, slot) in [(&blocked_signature, 20_i64), (&available_signature, 10_i64)] {
            sqlx::query(
                "INSERT INTO solana_address_history_signatures
                 (cluster, address, signature, slot, succeeded, provider)
                 VALUES ('devnet', $1, $2, $3, TRUE, 'rpc.example.test')",
            )
            .bind(&address)
            .bind(signature)
            .bind(slot)
            .execute(&pool)
            .await
            .unwrap();
        }

        let indexed_addresses =
            indexed_addresses_for_signature(&pool, "devnet", &blocked_signature, 100)
                .await
                .unwrap();
        assert_eq!(indexed_addresses, vec![address.clone()]);
        assert!(
            indexed_addresses_for_signature(&pool, "", &blocked_signature, 100)
                .await
                .is_err()
        );
        assert!(
            indexed_addresses_for_signature(&pool, "devnet", &blocked_signature, 101)
                .await
                .is_err()
        );

        let second_address = format!("decode-address-next-{suffix}");
        sqlx::query(
            "INSERT INTO solana_address_history_checkpoints (cluster, address, provider)
             VALUES ('devnet', $1, 'rpc.example.test')",
        )
        .bind(&second_address)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO solana_address_history_signatures
             (cluster, address, signature, slot, succeeded, provider)
             VALUES ('devnet', $1, $2, 20, TRUE, 'rpc.example.test')",
        )
        .bind(&second_address)
        .bind(&blocked_signature)
        .execute(&pool)
        .await
        .unwrap();

        assert_eq!(
            indexed_addresses_for_signature(&pool, "devnet", &blocked_signature, 100)
                .await
                .unwrap(),
            vec![address.clone(), second_address.clone()]
        );
        assert!(
            persist_decoded(
                &pool,
                "devnet",
                &address,
                &blocked_signature,
                "rpc.example.test",
                &[],
            )
            .await
            .unwrap()
        );
        assert_eq!(
            indexed_addresses_for_signature(&pool, "devnet", &blocked_signature, 100)
                .await
                .unwrap(),
            vec![second_address.clone()]
        );

        let initial = pending_decodes(&pool, "devnet", &address, 1).await.unwrap();
        assert_eq!(initial[0].signature, available_signature);

        sqlx::query(
            "DELETE FROM solana_address_movement_decodes
             WHERE cluster = 'devnet' AND address = $1 AND signature = $2",
        )
        .bind(&address)
        .bind(&blocked_signature)
        .execute(&pool)
        .await
        .unwrap();

        crate::indexer::solana_metadata_gaps::record(
            &pool,
            "devnet",
            &blocked_signature,
            "rpc.example.test",
            StatusCode::BAD_GATEWAY,
            false,
        )
        .await
        .unwrap();

        let next = pending_decodes(&pool, "devnet", &address, 1).await.unwrap();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].signature, available_signature);
        assert_eq!(
            deferred_decodes(&pool, "devnet", &address).await.unwrap(),
            1
        );

        crate::indexer::solana_metadata_gaps::resolve_with_metadata(
            &pool,
            "devnet",
            &blocked_signature,
            r#"{"slot":20}"#,
        )
        .await
        .unwrap();

        let recovered = pending_decodes(&pool, "devnet", &address, 2).await.unwrap();
        assert_eq!(recovered.len(), 2);
        assert_eq!(recovered[0].signature, blocked_signature);
        assert_eq!(
            deferred_decodes(&pool, "devnet", &address).await.unwrap(),
            0
        );

        sqlx::query("DELETE FROM solana_address_history_checkpoints WHERE cluster = 'devnet' AND address = $1")
            .bind(&address)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM solana_address_history_checkpoints WHERE cluster = 'devnet' AND address = $1")
            .bind(&second_address)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM solana_metadata_gaps WHERE cluster = 'devnet' AND signature = $1")
            .bind(&blocked_signature)
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query("SELECT pg_advisory_unlock(712345678901)")
            .execute(&mut *lock)
            .await
            .unwrap();
        drop(lock);
        pool.close().await;
    }

    fn test_suffix() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    }
}
