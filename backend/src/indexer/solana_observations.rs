use anyhow::{Result, bail};
use sqlx::PgPool;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolanaObservation {
    pub cluster: String,
    pub signature: String,
    pub slot: i64,
    pub blockhash: String,
    pub provider: String,
    pub commitment: String,
    pub status: String,
    pub revision: i64,
}

fn commitment_rank(value: &str) -> Option<u8> {
    match value {
        "processed" => Some(0),
        "confirmed" => Some(1),
        "finalized" => Some(2),
        _ => None,
    }
}

fn validate(
    cluster: &str,
    signature: &str,
    slot: i64,
    blockhash: &str,
    provider: &str,
    commitment: &str,
) -> Result<()> {
    if !["mainnet-beta", "devnet", "testnet"].contains(&cluster)
        || signature.is_empty()
        || blockhash.is_empty()
        || provider.is_empty()
        || slot < 0
        || commitment_rank(commitment).is_none()
    {
        bail!("invalid Solana observation");
    }
    Ok(())
}

/// Insert an observation or monotonically advance its commitment.
/// A different blockhash is rejected and must be handled with replace_fork.
pub async fn record(pool: &PgPool, observation: &SolanaObservation) -> Result<bool> {
    validate(
        &observation.cluster,
        &observation.signature,
        observation.slot,
        &observation.blockhash,
        &observation.provider,
        &observation.commitment,
    )?;

    let mut tx = pool.begin().await?;
    let current = sqlx::query_as::<_, (i64, String, String, String)>(
        "SELECT slot, blockhash, commitment, status FROM solana_observations \
         WHERE cluster = $1 AND signature = $2 AND (status = 'canonical' OR blockhash = $3) \
         ORDER BY (status = 'canonical') DESC LIMIT 1 FOR UPDATE",
    )
    .bind(&observation.cluster)
    .bind(&observation.signature)
    .bind(&observation.blockhash)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some((slot, blockhash, commitment, status)) = current {
        if blockhash != observation.blockhash {
            bail!("Solana fork conflict: use replace_fork to change the canonical blockhash");
        }
        if slot != observation.slot {
            bail!("Solana observation slot conflicts with the stored blockhash");
        }
        if status == "orphaned" {
            bail!("orphaned Solana observations cannot be promoted");
        }
        if commitment_rank(&observation.commitment).unwrap_or(0)
            <= commitment_rank(&commitment).unwrap_or(0)
        {
            tx.commit().await?;
            return Ok(false);
        }
        sqlx::query(
            "UPDATE solana_observations SET commitment = $4, provider = $5, \
             finalized_at = CASE WHEN $4 = 'finalized' THEN NOW() ELSE finalized_at END, \
             revision = revision + 1 WHERE cluster = $1 AND signature = $2 AND blockhash = $3",
        )
        .bind(&observation.cluster)
        .bind(&observation.signature)
        .bind(&observation.blockhash)
        .bind(&observation.commitment)
        .bind(&observation.provider)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO solana_observation_events \
             (cluster, signature, blockhash, event_type, commitment, provider) \
             VALUES ($1, $2, $3, 'commitment_advanced', $4, $5)",
        )
        .bind(&observation.cluster)
        .bind(&observation.signature)
        .bind(&observation.blockhash)
        .bind(&observation.commitment)
        .bind(&observation.provider)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query(
            "INSERT INTO solana_observations \
             (cluster, signature, slot, blockhash, provider, commitment, status, finalized_at) \
             VALUES ($1, $2, $3, $4, $5, $6, 'canonical', \
             CASE WHEN $6 = 'finalized' THEN NOW() ELSE NULL END)",
        )
        .bind(&observation.cluster)
        .bind(&observation.signature)
        .bind(observation.slot)
        .bind(&observation.blockhash)
        .bind(&observation.provider)
        .bind(&observation.commitment)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO solana_observation_events \
             (cluster, signature, blockhash, event_type, commitment, provider) \
             VALUES ($1, $2, $3, 'observed', $4, $5)",
        )
        .bind(&observation.cluster)
        .bind(&observation.signature)
        .bind(&observation.blockhash)
        .bind(&observation.commitment)
        .bind(&observation.provider)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(true)
}

/// Explicitly invalidate the current canonical observation after fork evidence.
pub async fn orphan(
    pool: &PgPool,
    cluster: &str,
    signature: &str,
    blockhash: &str,
    provider: &str,
) -> Result<bool> {
    if !["mainnet-beta", "devnet", "testnet"].contains(&cluster)
        || signature.is_empty()
        || blockhash.is_empty()
        || provider.is_empty()
    {
        bail!("invalid Solana orphan observation");
    }
    let mut tx = pool.begin().await?;
    let current = sqlx::query_as::<_, (String, String)>(
        "SELECT commitment, status FROM solana_observations \
         WHERE cluster = $1 AND signature = $2 AND blockhash = $3 FOR UPDATE",
    )
    .bind(cluster)
    .bind(signature)
    .bind(blockhash)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((commitment, status)) = current else {
        tx.commit().await?;
        return Ok(false);
    };
    if status == "orphaned" {
        tx.commit().await?;
        return Ok(false);
    }
    if commitment == "finalized" {
        bail!("finalized Solana observations cannot be orphaned");
    }

    sqlx::query(
        "UPDATE solana_observations SET status = 'orphaned', orphaned_at = NOW(), \
         revision = revision + 1 WHERE cluster = $1 AND signature = $2 AND blockhash = $3",
    )
    .bind(cluster)
    .bind(signature)
    .bind(blockhash)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO solana_observation_events \
         (cluster, signature, blockhash, event_type, commitment, provider) \
         VALUES ($1, $2, $3, 'orphaned', $4, $5)",
    )
    .bind(cluster)
    .bind(signature)
    .bind(blockhash)
    .bind(commitment)
    .bind(provider)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(true)
}

/// Replace an orphaned fork observation with the provider-confirmed canonical version.
pub async fn replace_fork(pool: &PgPool, observation: &SolanaObservation) -> Result<bool> {
    validate(
        &observation.cluster,
        &observation.signature,
        observation.slot,
        &observation.blockhash,
        &observation.provider,
        &observation.commitment,
    )?;
    let mut tx = pool.begin().await?;
    let current = sqlx::query_as::<_, (i64, String, String, String)>(
        "SELECT slot, blockhash, commitment, status FROM solana_observations \
         WHERE cluster = $1 AND signature = $2 AND status = 'canonical' FOR UPDATE",
    )
    .bind(&observation.cluster)
    .bind(&observation.signature)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some((slot, blockhash, commitment, _)) = current {
        if blockhash != observation.blockhash && commitment == "finalized" {
            bail!("finalized Solana observations cannot be replaced by fork evidence");
        }
        if blockhash == observation.blockhash {
            if slot != observation.slot {
                bail!("Solana observation slot conflicts with the stored blockhash");
            }
            if commitment_rank(&observation.commitment).unwrap_or(0)
                <= commitment_rank(&commitment).unwrap_or(0)
            {
                tx.commit().await?;
                return Ok(false);
            }
            sqlx::query(
                "UPDATE solana_observations SET commitment = $4, provider = $5, \
                 finalized_at = CASE WHEN $4 = 'finalized' THEN NOW() ELSE finalized_at END, \
                 revision = revision + 1 WHERE cluster = $1 AND signature = $2 AND blockhash = $3",
            )
            .bind(&observation.cluster)
            .bind(&observation.signature)
            .bind(&observation.blockhash)
            .bind(&observation.commitment)
            .bind(&observation.provider)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO solana_observation_events \
                 (cluster, signature, blockhash, event_type, commitment, provider) \
                 VALUES ($1, $2, $3, 'commitment_advanced', $4, $5)",
            )
            .bind(&observation.cluster)
            .bind(&observation.signature)
            .bind(&observation.blockhash)
            .bind(&observation.commitment)
            .bind(&observation.provider)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            return Ok(true);
        }
        sqlx::query(
            "UPDATE solana_observations SET status = 'orphaned', orphaned_at = NOW(), \
             revision = revision + 1 WHERE cluster = $1 AND signature = $2 AND blockhash = $3",
        )
        .bind(&observation.cluster)
        .bind(&observation.signature)
        .bind(&blockhash)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO solana_observation_events \
             (cluster, signature, blockhash, event_type, commitment, provider) \
             VALUES ($1, $2, $3, 'orphaned', $4, $5)",
        )
        .bind(&observation.cluster)
        .bind(&observation.signature)
        .bind(&blockhash)
        .bind(&commitment)
        .bind(&observation.provider)
        .execute(&mut *tx)
        .await?;
    }

    let previous = sqlx::query_as::<_, (i64, String)>(
        "SELECT slot, status FROM solana_observations \
         WHERE cluster = $1 AND signature = $2 AND blockhash = $3 FOR UPDATE",
    )
    .bind(&observation.cluster)
    .bind(&observation.signature)
    .bind(&observation.blockhash)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some((slot, _)) = previous {
        if slot != observation.slot {
            bail!("Solana observation slot conflicts with the stored blockhash");
        }
        sqlx::query(
            "UPDATE solana_observations SET slot = $4, provider = $5, commitment = $6, \
             status = 'canonical', observed_at = NOW(), finalized_at = \
             CASE WHEN $6 = 'finalized' THEN NOW() ELSE NULL END, orphaned_at = NULL, \
             revision = revision + 1 WHERE cluster = $1 AND signature = $2 AND blockhash = $3",
        )
        .bind(&observation.cluster)
        .bind(&observation.signature)
        .bind(&observation.blockhash)
        .bind(observation.slot)
        .bind(&observation.provider)
        .bind(&observation.commitment)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query(
            "INSERT INTO solana_observations \
             (cluster, signature, slot, blockhash, provider, commitment, status, finalized_at) \
             VALUES ($1, $2, $3, $4, $5, $6, 'canonical', \
             CASE WHEN $6 = 'finalized' THEN NOW() ELSE NULL END)",
        )
        .bind(&observation.cluster)
        .bind(&observation.signature)
        .bind(observation.slot)
        .bind(&observation.blockhash)
        .bind(&observation.provider)
        .bind(&observation.commitment)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO solana_observation_events \
         (cluster, signature, blockhash, event_type, commitment, provider) \
         VALUES ($1, $2, $3, 'recanonicalized', $4, $5)",
    )
    .bind(&observation.cluster)
    .bind(&observation.signature)
    .bind(&observation.blockhash)
    .bind(&observation.commitment)
    .bind(&observation.provider)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commitment_order_is_monotonic() {
        assert!(commitment_rank("processed") < commitment_rank("confirmed"));
        assert!(commitment_rank("confirmed") < commitment_rank("finalized"));
        assert_eq!(commitment_rank("unknown"), None);
    }

    #[test]
    fn rejects_unknown_cluster_and_commitment() {
        assert!(validate("localnet", "sig", 1, "hash", "rpc", "processed").is_err());
        assert!(validate("devnet", "sig", 1, "hash", "rpc", "rooted").is_err());
    }

    #[test]
    fn rejects_invalid_observation_fields() {
        assert!(validate("devnet", "", 1, "hash", "rpc", "processed").is_err());
        assert!(validate("devnet", "sig", -1, "hash", "rpc", "processed").is_err());
        assert!(validate("devnet", "sig", 1, "", "rpc", "processed").is_err());
    }

    #[tokio::test]
    async fn database_lifecycle_is_auditable_and_replay_safe() {
        let Ok(database_url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&database_url)
            .await
            .unwrap();
        sqlx::query("SELECT pg_advisory_lock(712345678901)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::raw_sql(include_str!(
            "../../migrations/0001_solana_observations.sql"
        ))
        .execute(&pool)
        .await
        .unwrap();

        static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let signature = format!(
            "integration-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let make_observation = |blockhash: &str, commitment: &str| SolanaObservation {
            cluster: "devnet".into(),
            signature: signature.clone(),
            slot: 42,
            blockhash: blockhash.into(),
            provider: "rpc.example.test".into(),
            commitment: commitment.into(),
            status: "canonical".into(),
            revision: 1,
        };

        let processed = make_observation("block-a", "processed");
        assert!(record(&pool, &processed).await.unwrap());
        assert!(
            record(
                &pool,
                &SolanaObservation {
                    slot: 43,
                    ..processed.clone()
                }
            )
            .await
            .is_err()
        );
        assert!(!record(&pool, &processed).await.unwrap());
        assert!(
            record(&pool, &make_observation("block-a", "confirmed"))
                .await
                .unwrap()
        );
        let replacement = make_observation("block-b", "finalized");
        assert!(replace_fork(&pool, &replacement).await.unwrap());
        assert!(
            replace_fork(
                &pool,
                &SolanaObservation {
                    slot: 43,
                    ..replacement.clone()
                }
            )
            .await
            .is_err()
        );
        assert!(!replace_fork(&pool, &replacement).await.unwrap());
        assert!(
            replace_fork(
                &pool,
                &SolanaObservation {
                    blockhash: "block-a".into(),
                    slot: 43,
                    ..replacement.clone()
                }
            )
            .await
            .is_err()
        );
        assert!(record(&pool, &processed).await.is_err());

        let previous = sqlx::query_as::<_, (String, i64)>(
            "SELECT status, revision FROM solana_observations \
             WHERE cluster = 'devnet' AND signature = $1 AND blockhash = 'block-a'",
        )
        .bind(&signature)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(previous.0, "orphaned");
        assert_eq!(previous.1, 3);

        let current = sqlx::query_as::<_, (String, String, i64)>(
            "SELECT status, commitment, revision FROM solana_observations \
             WHERE cluster = 'devnet' AND signature = $1 AND blockhash = 'block-b'",
        )
        .bind(&signature)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(current, ("canonical".into(), "finalized".into(), 1));

        let event_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM solana_observation_events \
             WHERE cluster = 'devnet' AND signature = $1",
        )
        .bind(&signature)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(event_count, 4);

        let orphan_signature = format!("{signature}-orphan");
        let orphaned = SolanaObservation {
            signature: orphan_signature.clone(),
            ..processed.clone()
        };
        assert!(record(&pool, &orphaned).await.unwrap());
        assert!(
            orphan(
                &pool,
                "devnet",
                &orphan_signature,
                "block-a",
                "rpc.example.test"
            )
            .await
            .unwrap()
        );
        assert!(
            !orphan(
                &pool,
                "devnet",
                &orphan_signature,
                "block-a",
                "rpc.example.test"
            )
            .await
            .unwrap()
        );
        assert!(record(&pool, &orphaned).await.is_err());

        let finalized_signature = format!("{signature}-finalized");
        let finalized = SolanaObservation {
            signature: finalized_signature.clone(),
            commitment: "finalized".into(),
            ..processed.clone()
        };
        assert!(record(&pool, &finalized).await.unwrap());
        assert!(
            orphan(
                &pool,
                "devnet",
                &finalized_signature,
                "block-a",
                "rpc.example.test"
            )
            .await
            .is_err()
        );
        assert!(
            replace_fork(
                &pool,
                &SolanaObservation {
                    blockhash: "block-finalized-fork".into(),
                    ..finalized.clone()
                }
            )
            .await
            .is_err()
        );
        let finalized_state = sqlx::query_as::<_, (String, String, i64)>(
            "SELECT status, commitment, revision FROM solana_observations WHERE cluster = 'devnet' AND signature = $1 AND blockhash = 'block-a'",
        )
        .bind(&finalized_signature)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(finalized_state, ("canonical".into(), "finalized".into(), 1));

        sqlx::query(
            "DELETE FROM solana_observation_events WHERE cluster = 'devnet' AND signature LIKE $1",
        )
        .bind(format!("{signature}%"))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "DELETE FROM solana_observations WHERE cluster = 'devnet' AND signature LIKE $1",
        )
        .bind(format!("{signature}%"))
        .execute(&pool)
        .await
        .unwrap();
        let unlocked: bool =
            sqlx::query_scalar("SELECT pg_advisory_unlock(712345678901)")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(unlocked);
    }
}
