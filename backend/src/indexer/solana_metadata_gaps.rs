use axum::http::StatusCode;
use serde::Serialize;
use sqlx::PgPool;

const MAX_ATTEMPTS: i32 = 8;
const CLAIM_LEASE_SECONDS: i32 = 600;

#[derive(Debug)]
pub struct DueSolanaMetadataGap {
    pub cluster: String,
    pub signature: String,
    pub attempts: i32,
}

#[derive(Debug, Serialize)]
pub struct SolanaMetadataGap {
    pub cluster: String,
    pub signature: String,
    pub provider: String,
    pub status: String,
    pub retryable: bool,
    pub attempts: i32,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub next_retry_at: Option<String>,
    pub resolved_at: Option<String>,
    pub last_http_status: i16,
    pub recovered_metadata: Option<serde_json::Value>,
}

fn classify(status: StatusCode, malformed: bool) -> (&'static str, bool) {
    if malformed {
        return ("malformed", false);
    }
    match status {
        StatusCode::NOT_FOUND => ("missing", true),
        StatusCode::GONE => ("pruned", false),
        StatusCode::NOT_IMPLEMENTED => ("unsupported", false),
        _ => ("provider_unavailable", true),
    }
}

pub async fn record(
    pool: &PgPool,
    cluster: &str,
    signature: &str,
    provider: &str,
    http_status: StatusCode,
    malformed: bool,
) -> Result<(), sqlx::Error> {
    let (status, retryable) = classify(http_status, malformed);
    sqlx::query(
        "INSERT INTO solana_metadata_gaps \
         (cluster, signature, provider, status, retryable, last_http_status, next_retry_at) \
         VALUES ($1, $2, $3, $4, $5, $6, \
         CASE WHEN $5 THEN NOW() + INTERVAL '1 minute' ELSE NULL END) \
         ON CONFLICT (cluster, signature) DO UPDATE SET \
         provider = EXCLUDED.provider, status = EXCLUDED.status, \
         retryable = EXCLUDED.retryable AND solana_metadata_gaps.attempts + 1 < $7, \
         attempts = solana_metadata_gaps.attempts + 1, last_seen_at = NOW(), \
         last_http_status = EXCLUDED.last_http_status, resolved_at = NULL, \
         recovered_metadata = NULL, next_retry_at = CASE \
         WHEN EXCLUDED.retryable AND solana_metadata_gaps.attempts + 1 < $7 THEN \
         NOW() + make_interval(secs => LEAST(3600, 60 * \
         power(2, LEAST(solana_metadata_gaps.attempts, 5))::int)) ELSE NULL END",
    )
    .bind(cluster)
    .bind(signature)
    .bind(provider)
    .bind(status)
    .bind(retryable)
    .bind(http_status.as_u16() as i16)
    .bind(MAX_ATTEMPTS)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn record_retry_failure(
    pool: &PgPool,
    cluster: &str,
    signature: &str,
    provider: &str,
    http_status: StatusCode,
    malformed: bool,
) -> Result<(), sqlx::Error> {
    let (status, retryable) = classify(http_status, malformed);
    sqlx::query(
        "UPDATE solana_metadata_gaps SET status = $4, \
         retryable = $5 AND attempts + 1 < $7, attempts = attempts + 1, \
         last_seen_at = NOW(), last_http_status = $6, \
         next_retry_at = CASE WHEN $5 AND attempts + 1 < $7 THEN \
         NOW() + make_interval(secs => LEAST(3600, 60 * \
         power(2, LEAST(attempts, 5))::int)) ELSE NULL END \
         WHERE cluster = $1 AND signature = $2 AND provider = $3 AND resolved_at IS NULL",
    )
    .bind(cluster)
    .bind(signature)
    .bind(provider)
    .bind(status)
    .bind(retryable)
    .bind(http_status.as_u16() as i16)
    .bind(MAX_ATTEMPTS)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn resolve(pool: &PgPool, cluster: &str, signature: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE solana_metadata_gaps SET resolved_at = NOW(), next_retry_at = NULL, \
         last_seen_at = NOW() WHERE cluster = $1 AND signature = $2 AND resolved_at IS NULL",
    )
    .bind(cluster)
    .bind(signature)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn resolve_with_metadata(
    pool: &PgPool,
    cluster: &str,
    signature: &str,
    metadata: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE solana_metadata_gaps SET resolved_at = NOW(), next_retry_at = NULL, \
         recovered_metadata = $3::jsonb, last_seen_at = NOW() \
         WHERE cluster = $1 AND signature = $2 AND resolved_at IS NULL",
    )
    .bind(cluster)
    .bind(signature)
    .bind(metadata)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn claim_due(
    pool: &PgPool,
    cluster: &str,
    provider: &str,
    limit: i64,
) -> Result<Vec<DueSolanaMetadataGap>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (String, String, i32)>(
        "WITH due AS (SELECT cluster, signature FROM solana_metadata_gaps \
         WHERE cluster = $1 AND provider = $2 AND retryable \
           AND resolved_at IS NULL AND next_retry_at <= NOW() AND attempts < $4 \
         ORDER BY next_retry_at LIMIT $3 FOR UPDATE SKIP LOCKED) \
         UPDATE solana_metadata_gaps AS gaps \
         SET next_retry_at = NOW() + make_interval(secs => $5::double precision) \
         FROM due WHERE gaps.cluster = due.cluster AND gaps.signature = due.signature \
         RETURNING gaps.cluster, gaps.signature, gaps.attempts",
    )
    .bind(cluster)
    .bind(provider)
    .bind(limit)
    .bind(MAX_ATTEMPTS)
    .bind(CLAIM_LEASE_SECONDS)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(cluster, signature, attempts)| DueSolanaMetadataGap {
            cluster,
            signature,
            attempts,
        })
        .collect())
}

pub async fn get(
    pool: &PgPool,
    cluster: &str,
    signature: &str,
) -> Result<Option<SolanaMetadataGap>, sqlx::Error> {
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            String,
            bool,
            i32,
            String,
            String,
            Option<String>,
            Option<String>,
            i16,
            Option<serde_json::Value>,
        ),
    >(
        "SELECT cluster, signature, provider, status, retryable, attempts,
         first_seen_at::text, last_seen_at::text, next_retry_at::text, resolved_at::text,
         last_http_status, recovered_metadata
         FROM solana_metadata_gaps WHERE cluster = $1 AND signature = $2",
    )
    .bind(cluster)
    .bind(signature)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(
        |(
            cluster,
            signature,
            provider,
            status,
            retryable,
            attempts,
            first_seen_at,
            last_seen_at,
            next_retry_at,
            resolved_at,
            last_http_status,
            recovered_metadata,
        )| SolanaMetadataGap {
            cluster,
            signature,
            provider,
            status,
            retryable,
            attempts,
            first_seen_at,
            last_seen_at,
            next_retry_at,
            resolved_at,
            last_http_status,
            recovered_metadata,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_provider_gap_retry_policy() {
        assert_eq!(classify(StatusCode::NOT_FOUND, false), ("missing", true));
        assert_eq!(classify(StatusCode::GONE, false), ("pruned", false));
        assert_eq!(
            classify(StatusCode::NOT_IMPLEMENTED, false),
            ("unsupported", false)
        );
        assert_eq!(
            classify(StatusCode::BAD_GATEWAY, false),
            ("provider_unavailable", true)
        );
        assert_eq!(
            classify(StatusCode::BAD_GATEWAY, true),
            ("malformed", false)
        );
    }

    #[tokio::test]
    async fn metadata_gap_state_is_persisted_retried_and_resolved() {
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

        sqlx::raw_sql(include_str!(
            "../../migrations/0001_solana_observations.sql"
        ))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(include_str!(
            "../../migrations/0002_solana_metadata_gaps.sql"
        ))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(include_str!(
            "../../migrations/0003_solana_malformed_metadata_gaps.sql"
        ))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(include_str!(
            "../../migrations/0004_solana_recovered_metadata.sql"
        ))
        .execute(&pool)
        .await
        .unwrap();

        let signature = format!("gap-test-{}", std::process::id());
        record(
            &pool,
            "devnet",
            &signature,
            "rpc.example.test",
            StatusCode::NOT_FOUND,
            false,
        )
        .await
        .unwrap();
        let first = get(&pool, "devnet", &signature).await.unwrap().unwrap();
        assert_eq!(first.status, "missing");
        assert!(first.retryable);
        assert_eq!(first.attempts, 1);
        assert!(first.next_retry_at.is_some());

        sqlx::query(
            "UPDATE solana_metadata_gaps SET next_retry_at = NOW() \
             WHERE cluster = 'devnet' AND signature = $1",
        )
        .bind(&signature)
        .execute(&pool)
        .await
        .unwrap();
        let claimed = claim_due(&pool, "devnet", "rpc.example.test", 10)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].signature, signature);
        assert!(
            claim_due(&pool, "devnet", "rpc.example.test", 10)
                .await
                .unwrap()
                .is_empty()
        );

        record_retry_failure(
            &pool,
            "devnet",
            &signature,
            "rpc.example.test",
            StatusCode::BAD_GATEWAY,
            false,
        )
        .await
        .unwrap();
        let retried = get(&pool, "devnet", &signature).await.unwrap().unwrap();
        assert_eq!(retried.status, "provider_unavailable");
        assert_eq!(retried.attempts, 2);

        record(
            &pool,
            "devnet",
            &signature,
            "rpc.example.test",
            StatusCode::BAD_GATEWAY,
            true,
        )
        .await
        .unwrap();
        let malformed = get(&pool, "devnet", &signature).await.unwrap().unwrap();
        assert_eq!(malformed.status, "malformed");
        assert!(!malformed.retryable);
        assert!(malformed.next_retry_at.is_none());

        resolve_with_metadata(&pool, "devnet", &signature, r#"{"slot":42}"#)
            .await
            .unwrap();
        let resolved = get(&pool, "devnet", &signature).await.unwrap().unwrap();
        assert!(resolved.resolved_at.is_some());
        assert!(resolved.next_retry_at.is_none());
        assert_eq!(
            resolved.recovered_metadata,
            Some(serde_json::json!({ "slot": 42 }))
        );

        record_retry_failure(
            &pool,
            "devnet",
            &signature,
            "rpc.example.test",
            StatusCode::BAD_GATEWAY,
            false,
        )
        .await
        .unwrap();
        let still_resolved = get(&pool, "devnet", &signature).await.unwrap().unwrap();
        assert!(still_resolved.resolved_at.is_some());
        assert_eq!(
            still_resolved.recovered_metadata,
            Some(serde_json::json!({ "slot": 42 }))
        );

        sqlx::query("DELETE FROM solana_metadata_gaps WHERE cluster = 'devnet' AND signature = $1")
            .bind(&signature)
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query("SELECT pg_advisory_unlock(712345678901)")
            .execute(&mut *_lock)
            .await
            .unwrap();
        pool.close().await;
    }
}
