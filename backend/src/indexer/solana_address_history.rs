use anyhow::{Result, bail};
use serde::Serialize;
use sqlx::PgPool;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AddressHistoryCheckpoint {
    pub cluster: String,
    pub address: String,
    pub provider: String,
    pub next_before: Option<String>,
    pub pages_indexed: i64,
    pub signatures_indexed: i64,
    pub exhausted: bool,
    pub last_indexed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureRecord {
    pub signature: String,
    pub slot: i64,
    pub succeeded: bool,
}

pub async fn checkpoint(
    pool: &PgPool,
    cluster: &str,
    address: &str,
) -> Result<Option<AddressHistoryCheckpoint>> {
    read_checkpoint(pool, cluster, address).await
}

async fn read_checkpoint(
    pool: &PgPool,
    cluster: &str,
    address: &str,
) -> Result<Option<AddressHistoryCheckpoint>> {
    sqlx::query_as::<_, (String, String, String, Option<String>, i64, i64, bool, Option<String>)>(
        "SELECT cluster, address, provider, next_before, pages_indexed, signatures_indexed,
                exhausted, last_indexed_at::text
         FROM solana_address_history_checkpoints
         WHERE cluster = $1 AND address = $2",
    )
    .bind(cluster)
    .bind(address)
    .fetch_optional(pool)
    .await
    .map(|row| {
        row.map(
            |(cluster, address, provider, next_before, pages_indexed, signatures_indexed,
              exhausted, last_indexed_at)| AddressHistoryCheckpoint {
                cluster,
                address,
                provider,
                next_before,
                pages_indexed,
                signatures_indexed,
                exhausted,
                last_indexed_at,
            },
        )
    })
}

/// Persist one provider page and advance its cursor in the same transaction.
/// The expected cursor prevents concurrent requests from moving a checkpoint backwards.
pub async fn persist_page(
    pool: &PgPool,
    cluster: &str,
    address: &str,
    provider: &str,
    expected_before: Option<&str>,
    next_before: Option<&str>,
    exhausted: bool,
    signatures: &[SignatureRecord],
) -> Result<AddressHistoryCheckpoint> {
    if !["mainnet-beta", "devnet", "testnet"].contains(&cluster)
        || address.is_empty()
        || provider.is_empty()
        || (exhausted && next_before.is_some())
        || (!exhausted && next_before.is_none())
        || (next_before.is_some() && next_before == expected_before)
        || signatures.iter().any(|record| record.slot < 0 || record.signature.is_empty())
    {
        bail!("invalid Solana address-history page");
    }

    let mut tx = pool.begin().await?;
    let lock_key = format!("{cluster}:{address}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(&lock_key)
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "INSERT INTO solana_address_history_checkpoints (cluster, address, provider)
         VALUES ($1, $2, $3)
         ON CONFLICT (cluster, address) DO NOTHING",
    )
    .bind(cluster)
    .bind(address)
    .bind(provider)
    .execute(&mut *tx)
    .await?;

    let current = sqlx::query_as::<_, (Option<String>, bool)>(
        "SELECT next_before, exhausted
         FROM solana_address_history_checkpoints
         WHERE cluster = $1 AND address = $2
         FOR UPDATE",
    )
    .bind(cluster)
    .bind(address)
    .fetch_one(&mut *tx)
    .await?;

    if current.0.as_deref() != expected_before || current.1 {
        bail!("Solana address-history checkpoint changed; reload before indexing another page");
    }

    let mut inserted = 0_i64;
    for record in signatures {
        let result = sqlx::query(
            "INSERT INTO solana_address_history_signatures
             (cluster, address, signature, slot, succeeded, provider)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (cluster, address, signature) DO NOTHING",
        )
        .bind(cluster)
        .bind(address)
        .bind(&record.signature)
        .bind(record.slot)
        .bind(record.succeeded)
        .bind(provider)
        .execute(&mut *tx)
        .await?;
        inserted += i64::try_from(result.rows_affected())?;
    }

    sqlx::query(
        "UPDATE solana_address_history_checkpoints
         SET provider = $3,
             next_before = $4,
             pages_indexed = pages_indexed + 1,
             signatures_indexed = signatures_indexed + $5,
             exhausted = $6,
             last_indexed_at = NOW(),
             updated_at = NOW()
         WHERE cluster = $1 AND address = $2",
    )
    .bind(cluster)
    .bind(address)
    .bind(provider)
    .bind(next_before)
    .bind(inserted)
    .bind(exhausted)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    read_checkpoint(pool, cluster, address)
        .await?
        .ok_or_else(|| anyhow::anyhow!("persisted Solana address-history checkpoint disappeared"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_page_and_checkpoint_transitions() {
        let invalid = SignatureRecord {
            signature: "sig".into(),
            slot: -1,
            succeeded: true,
        };
        assert!(validate_page("devnet", "address", "rpc", None, Some("cursor"), false, &[]).is_ok());
        assert!(validate_page("localnet", "address", "rpc", None, Some("cursor"), false, &[]).is_err());
        assert!(validate_page("devnet", "address", "rpc", None, None, false, &[]).is_err());
        assert!(validate_page("devnet", "address", "rpc", None, None, true, &[]).is_ok());
        assert!(validate_page("devnet", "address", "rpc", Some("same"), Some("same"), false, &[]).is_err());
        assert!(validate_page("devnet", "address", "rpc", None, None, true, &[invalid]).is_err());
    }

    fn validate_page(
        cluster: &str,
        address: &str,
        provider: &str,
        expected_before: Option<&str>,
        next_before: Option<&str>,
        exhausted: bool,
        signatures: &[SignatureRecord],
    ) -> Result<()> {
        if !["mainnet-beta", "devnet", "testnet"].contains(&cluster)
            || address.is_empty()
            || provider.is_empty()
            || (exhausted && next_before.is_some())
            || (!exhausted && next_before.is_none())
            || (next_before.is_some() && next_before == expected_before)
            || signatures.iter().any(|record| record.slot < 0 || record.signature.is_empty())
        {
            bail!("invalid Solana address-history page");
        }
        Ok(())
    }
}
