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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IndexedSignature {
    pub signature: String,
    pub slot: i64,
    pub succeeded: bool,
    pub provider: String,
    pub observed_at: String,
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
        || signatures
            .iter()
            .any(|record| record.slot < 0 || record.signature.is_empty())
    {
        bail!("invalid Solana address-history page");
    }
    Ok(())
}

pub async fn recent_signatures(
    pool: &PgPool,
    cluster: &str,
    address: &str,
    limit: u64,
) -> Result<Vec<IndexedSignature>> {
    if !(1..=500).contains(&limit) {
        bail!("invalid Solana address-history result limit");
    }
    let rows = sqlx::query_as::<_, (String, i64, bool, String, String)>(
        "SELECT signature, slot, succeeded, provider, observed_at::text
         FROM solana_address_history_signatures
         WHERE cluster = $1 AND address = $2
         ORDER BY slot DESC, signature DESC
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
            |(signature, slot, succeeded, provider, observed_at)| IndexedSignature {
                signature,
                slot,
                succeeded,
                provider,
                observed_at,
            },
        )
        .collect())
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
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            Option<String>,
            i64,
            i64,
            bool,
            Option<String>,
        ),
    >(
        "SELECT cluster, address, provider, next_before, pages_indexed, signatures_indexed,
                exhausted, last_indexed_at::text
         FROM solana_address_history_checkpoints
         WHERE cluster = $1 AND address = $2",
    )
    .bind(cluster)
    .bind(address)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(
        |(
            cluster,
            address,
            provider,
            next_before,
            pages_indexed,
            signatures_indexed,
            exhausted,
            last_indexed_at,
        )| AddressHistoryCheckpoint {
            cluster,
            address,
            provider,
            next_before,
            pages_indexed,
            signatures_indexed,
            exhausted,
            last_indexed_at,
        },
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressHistoryPage<'a> {
    pub cluster: &'a str,
    pub address: &'a str,
    pub provider: &'a str,
    pub expected_before: Option<&'a str>,
    pub next_before: Option<&'a str>,
    pub exhausted: bool,
    pub signatures: &'a [SignatureRecord],
}

/// Persist one provider page and advance its cursor in the same transaction.
/// The expected cursor prevents concurrent requests from moving a checkpoint backwards.
pub async fn persist_page(
    pool: &PgPool,
    page: AddressHistoryPage<'_>,
) -> Result<AddressHistoryCheckpoint> {
    let AddressHistoryPage {
        cluster,
        address,
        provider,
        expected_before,
        next_before,
        exhausted,
        signatures,
    } = page;
    validate_page(
        cluster,
        address,
        provider,
        expected_before,
        next_before,
        exhausted,
        signatures,
    )?;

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

    let current = sqlx::query_as::<_, (Option<String>, bool, String, i64)>(
        "SELECT next_before, exhausted, provider, pages_indexed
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
    if current.3 > 0 && current.2 != provider {
        bail!(
            "Solana address-history provider changed; use the original provider or start a separate checkpoint"
        );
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
        assert!(
            validate_page("devnet", "address", "rpc", None, Some("cursor"), false, &[]).is_ok()
        );
        assert!(
            validate_page(
                "localnet",
                "address",
                "rpc",
                None,
                Some("cursor"),
                false,
                &[]
            )
            .is_err()
        );
        assert!(validate_page("devnet", "address", "rpc", None, None, false, &[]).is_err());
        assert!(validate_page("devnet", "address", "rpc", None, None, true, &[]).is_ok());
        assert!(
            validate_page(
                "devnet",
                "address",
                "rpc",
                Some("same"),
                Some("same"),
                false,
                &[]
            )
            .is_err()
        );
        assert!(validate_page("devnet", "address", "rpc", None, None, true, &[invalid]).is_err());
    }

    #[tokio::test]
    async fn persisted_pages_resume_and_deduplicate_signatures() {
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
        sqlx::raw_sql(include_str!(
            "../../migrations/0005_solana_address_history.sql"
        ))
        .execute(&pool)
        .await
        .unwrap();

        let suffix = format!("{}-{}", std::process::id(), uuid_suffix());
        let address = format!("history-address-{suffix}");
        let first = SignatureRecord {
            signature: format!("history-signature-{suffix}"),
            slot: 100,
            succeeded: true,
        };
        let page_one = persist_page(
            &pool,
            AddressHistoryPage {
                cluster: "devnet",
                address: &address,
                provider: "rpc.example.test",
                expected_before: None,
                next_before: Some("history-cursor"),
                exhausted: false,
                signatures: std::slice::from_ref(&first),
            },
        )
        .await
        .unwrap();
        assert_eq!(page_one.pages_indexed, 1);
        assert_eq!(page_one.signatures_indexed, 1);
        assert_eq!(page_one.next_before.as_deref(), Some("history-cursor"));

        assert!(
            persist_page(
                &pool,
                AddressHistoryPage {
                    cluster: "devnet",
                    address: &address,
                    provider: "rpc.example.test",
                    expected_before: None,
                    next_before: Some("history-cursor"),
                    exhausted: false,
                    signatures: std::slice::from_ref(&first),
                },
            )
            .await
            .is_err()
        );

        let page_two = persist_page(
            &pool,
            AddressHistoryPage {
                cluster: "devnet",
                address: &address,
                provider: "rpc.example.test",
                expected_before: Some("history-cursor"),
                next_before: None,
                exhausted: true,
                signatures: std::slice::from_ref(&first),
            },
        )
        .await
        .unwrap();
        assert_eq!(page_two.pages_indexed, 2);
        assert_eq!(page_two.signatures_indexed, 1);
        assert!(page_two.exhausted);

        let indexed = recent_signatures(&pool, "devnet", &address, 10)
            .await
            .unwrap();
        assert_eq!(indexed.len(), 1);
        assert_eq!(indexed[0].signature, first.signature);

        sqlx::query("DELETE FROM solana_address_history_checkpoints WHERE cluster = 'devnet' AND address = $1")
            .bind(&address)
            .execute(&pool)
            .await
            .unwrap();
        let unlocked: bool = sqlx::query_scalar("SELECT pg_advisory_unlock(712345678901)")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        assert!(unlocked);
        drop(connection);
        pool.close().await;
    }

    fn uuid_suffix() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    }
}
