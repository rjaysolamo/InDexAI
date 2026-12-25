use crate::config::Config;
use anyhow::Result;
use sqlx::postgres::{PgPool, PgPoolOptions};

pub async fn initialize(config: &Config) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&config.database_url)
        .await?;

    sqlx::query("SELECT 1").execute(&pool).await?;
    sqlx::raw_sql(include_str!("../migrations/0001_solana_observations.sql"))
        .execute(&pool)
        .await?;
    sqlx::raw_sql(include_str!("../migrations/0002_solana_metadata_gaps.sql"))
        .execute(&pool)
        .await?;
    sqlx::raw_sql(include_str!(
        "../migrations/0003_solana_malformed_metadata_gaps.sql"
    ))
    .execute(&pool)
    .await?;
    sqlx::raw_sql(include_str!(
        "../migrations/0004_solana_recovered_metadata.sql"
    ))
    .execute(&pool)
    .await?;
    sqlx::raw_sql(include_str!(
        "../migrations/0005_solana_address_history.sql"
    ))
    .execute(&pool)
    .await?;
    sqlx::raw_sql(include_str!(
        "../migrations/0006_solana_address_movements.sql"
    ))
    .execute(&pool)
    .await?;
    sqlx::raw_sql(include_str!("../migrations/0007_ethereum_blocks.sql"))
        .execute(&pool)
        .await?;
    sqlx::raw_sql(include_str!(
        "../migrations/0008_ethereum_address_history_indexes.sql"
    ))
    .execute(&pool)
    .await?;

    println!("Database connection successful.");

    Ok(pool)
}
