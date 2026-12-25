use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;

use crate::rpc::RpcClient;
use sqlx::PgPool;

#[derive(Debug, Clone, Serialize)]
pub struct Block {
    pub block_number: u64,
    pub hash: String,
    pub parent_hash: String,
    pub timestamp: u64,
    pub miner: String,
    pub gas_limit: u64,
    pub gas_used: u64,
    pub transaction_count: usize,
    pub transactions: Vec<BlockTransaction>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BlockTransaction {
    pub hash: String,
    pub from_address: String,
    pub to_address: Option<String>,
    pub value: String,
    pub gas: String,
    pub gas_price: Option<String>,
    pub max_fee_per_gas: Option<String>,
    pub max_priority_fee_per_gas: Option<String>,
    pub input: Option<String>,
    pub transaction_type: Option<String>,
    pub nonce: u64,
    pub transaction_index: u64,
}

#[derive(Debug)]
pub struct BlockNotFound;

impl std::fmt::Display for BlockNotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "block not found")
    }
}

impl std::error::Error for BlockNotFound {}

/// Persist a fully parsed block atomically. A different hash at the same height
/// replaces the prior block, allowing indexed data to follow a canonical reorg.
pub async fn persist_block(pool: &PgPool, block: &Block) -> Result<()> {
    if block.transaction_count != block.transactions.len() {
        bail!("block transaction count does not match parsed transactions");
    }

    let block_number = i64::try_from(block.block_number)?;
    let timestamp = i64::try_from(block.timestamp)?;
    let gas_limit = i64::try_from(block.gas_limit)?;
    let gas_used = i64::try_from(block.gas_used)?;
    let transaction_count = i32::try_from(block.transactions.len())?;

    let mut seen_hashes = std::collections::HashSet::with_capacity(block.transactions.len());
    let mut seen_indices = std::collections::HashSet::with_capacity(block.transactions.len());
    for transaction in &block.transactions {
        if transaction.hash.trim().is_empty()
            || transaction.from_address.trim().is_empty()
            || !is_hex_quantity(&transaction.value)
            || !is_hex_quantity(&transaction.gas)
            || transaction
                .gas_price
                .as_deref()
                .is_some_and(|value| !is_hex_quantity(value))
            || transaction
                .max_fee_per_gas
                .as_deref()
                .is_some_and(|value| !is_hex_quantity(value))
            || transaction
                .max_priority_fee_per_gas
                .as_deref()
                .is_some_and(|value| !is_hex_quantity(value))
            || transaction.input.as_deref().is_some_and(|input| {
                !input.starts_with("0x")
                    || input.len() % 2 != 0
                    || !input[2..].bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            || !seen_hashes.insert(transaction.hash.as_str())
            || !seen_indices.insert(transaction.transaction_index)
        {
            bail!("invalid or duplicate Ethereum block transaction");
        }
        i64::try_from(transaction.nonce)?;
        i32::try_from(transaction.transaction_index)?;
    }

    let mut tx = pool.begin().await?;

    sqlx::query(
        "DELETE FROM ethereum_blocks
         WHERE block_number = $1 AND block_hash <> $2",
    )
    .bind(block_number)
    .bind(&block.hash)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO ethereum_blocks
         (block_number, block_hash, parent_hash, timestamp, miner,
          gas_limit, gas_used, transaction_count)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (block_number) DO UPDATE SET
           block_hash = EXCLUDED.block_hash,
           parent_hash = EXCLUDED.parent_hash,
           timestamp = EXCLUDED.timestamp,
           miner = EXCLUDED.miner,
           gas_limit = EXCLUDED.gas_limit,
           gas_used = EXCLUDED.gas_used,
           transaction_count = EXCLUDED.transaction_count,
           indexed_at = NOW()",
    )
    .bind(block_number)
    .bind(&block.hash)
    .bind(&block.parent_hash)
    .bind(timestamp)
    .bind(&block.miner)
    .bind(gas_limit)
    .bind(gas_used)
    .bind(transaction_count)
    .execute(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM ethereum_block_transactions WHERE block_number = $1")
        .bind(block_number)
        .execute(&mut *tx)
        .await?;

    for transaction in &block.transactions {
        sqlx::query(
            "INSERT INTO ethereum_block_transactions
             (transaction_hash, block_number, transaction_index, from_address,
              to_address, value, gas, gas_price, max_fee_per_gas,
              max_priority_fee_per_gas, input, transaction_type, nonce)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(&transaction.hash)
        .bind(block_number)
        .bind(i32::try_from(transaction.transaction_index)?)
        .bind(&transaction.from_address)
        .bind(&transaction.to_address)
        .bind(&transaction.value)
        .bind(&transaction.gas)
        .bind(&transaction.gas_price)
        .bind(&transaction.max_fee_per_gas)
        .bind(&transaction.max_priority_fee_per_gas)
        .bind(&transaction.input)
        .bind(&transaction.transaction_type)
        .bind(i64::try_from(transaction.nonce)?)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}

fn is_hex_quantity(value: &str) -> bool {
    value
        .strip_prefix("0x")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

pub async fn index_block(rpc: &RpcClient, block_number: u64) -> Result<Block> {
    let block_tag = format!("0x{block_number:x}");
    let response = rpc
        .call("eth_getBlockByNumber", serde_json::json!([block_tag, true]))
        .await?;

    if response.is_null() {
        return Err(BlockNotFound.into());
    }

    parse_block(response, block_number)
}

fn parse_block(value: Value, requested_number: u64) -> Result<Block> {
    let block_number = parse_quantity(required_string(&value, "number")?, "block number")?;
    if block_number != requested_number {
        bail!("provider returned a different block number than requested");
    }

    let transactions = value
        .get("transactions")
        .and_then(Value::as_array)
        .context("block transactions are missing or invalid")?
        .iter()
        .map(parse_transaction)
        .collect::<Result<Vec<_>>>()?;

    Ok(Block {
        block_number,
        hash: required_string(&value, "hash")?.to_owned(),
        parent_hash: required_string(&value, "parentHash")?.to_owned(),
        timestamp: parse_quantity(required_string(&value, "timestamp")?, "timestamp")?,
        miner: required_string(&value, "miner")?.to_owned(),
        gas_limit: parse_quantity(required_string(&value, "gasLimit")?, "gas limit")?,
        gas_used: parse_quantity(required_string(&value, "gasUsed")?, "gas used")?,
        transaction_count: transactions.len(),
        transactions,
    })
}

fn parse_transaction(value: &Value) -> Result<BlockTransaction> {
    let to_address = match value.get("to") {
        Some(Value::Null) | None => None,
        Some(Value::String(address)) => Some(address.clone()),
        Some(_) => bail!("transaction recipient is invalid"),
    };

    Ok(BlockTransaction {
        hash: required_string(value, "hash")?.to_owned(),
        from_address: required_string(value, "from")?.to_owned(),
        to_address,
        value: required_string(value, "value")?.to_owned(),
        gas: required_string(value, "gas")?.to_owned(),
        gas_price: value
            .get("gasPrice")
            .and_then(Value::as_str)
            .map(str::to_owned),
        max_fee_per_gas: value
            .get("maxFeePerGas")
            .and_then(Value::as_str)
            .map(str::to_owned),
        max_priority_fee_per_gas: value
            .get("maxPriorityFeePerGas")
            .and_then(Value::as_str)
            .map(str::to_owned),
        input: value
            .get("input")
            .and_then(Value::as_str)
            .map(str::to_owned),
        transaction_type: value.get("type").and_then(Value::as_str).map(str::to_owned),
        nonce: parse_quantity(required_string(value, "nonce")?, "transaction nonce")?,
        transaction_index: parse_quantity(
            required_string(value, "transactionIndex")?,
            "transaction index",
        )?,
    })
}

fn required_string<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value
        .get(field)
        .and_then(Value::as_str)
        .with_context(|| format!("provider response is missing {field}"))
}

fn parse_quantity(value: &str, field: &str) -> Result<u64> {
    let digits = value
        .strip_prefix("0x")
        .with_context(|| format!("{field} is not a hexadecimal quantity"))?;
    if digits.is_empty() {
        bail!("{field} is an empty hexadecimal quantity");
    }
    u64::from_str_radix(digits, 16).with_context(|| format!("{field} is out of range"))
}

#[cfg(test)]
mod tests {
    use super::{Block, BlockTransaction, parse_block, persist_block};
    use serde_json::json;

    fn sample_block() -> serde_json::Value {
        json!({
            "number": "0x2a",
            "hash": format!("0x{}", "a".repeat(64)),
            "parentHash": format!("0x{}", "b".repeat(64)),
            "timestamp": "0x65a0",
            "miner": format!("0x{}", "c".repeat(40)),
            "gasLimit": "0x1c9c380",
            "gasUsed": "0x5208",
            "transactions": [{
                "hash": format!("0x{}", "d".repeat(64)),
                "from": format!("0x{}", "e".repeat(40)),
                "to": format!("0x{}", "f".repeat(40)),
                "value": "0xde0b6b3a7640000",
                "gas": "0x5208",
                "gasPrice": "0x3b9aca00",
                "maxFeePerGas": "0x77359400",
                "maxPriorityFeePerGas": "0x3b9aca00",
                "input": "0x",
                "type": "0x2",
                "nonce": "0x2",
                "transactionIndex": "0x0"
            }]
        })
    }

    #[test]
    fn parses_block_metadata_and_full_transactions() {
        let block = parse_block(sample_block(), 42).unwrap();

        assert_eq!(block.block_number, 42);
        assert_eq!(block.timestamp, 0x65a0);
        assert_eq!(block.gas_used, 0x5208);
        assert_eq!(block.transaction_count, 1);
        assert_eq!(block.transactions[0].nonce, 2);
        assert_eq!(block.transactions[0].transaction_index, 0);
        let expected_to = format!("0x{}", "f".repeat(40));
        assert_eq!(
            block.transactions[0].to_address.as_deref(),
            Some(expected_to.as_str())
        );
    }

    #[test]
    fn rejects_a_block_number_mismatch() {
        assert!(parse_block(sample_block(), 43).is_err());
    }

    #[test]
    fn rejects_malformed_transaction_quantities() {
        let mut block = sample_block();
        block["transactions"][0]["nonce"] = json!("not-hex");

        assert!(parse_block(block, 42).is_err());
    }

    #[tokio::test]
    async fn block_persistence_is_idempotent_and_replaces_reorged_height() {
        let Ok(database_url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect(&database_url)
            .await
            .unwrap();
        let block_number = 9_000_000_000_i64 + i64::from(std::process::id());

        sqlx::raw_sql(include_str!("../../migrations/0007_ethereum_blocks.sql"))
            .execute(&pool)
            .await
            .unwrap();

        let block = Block {
            block_number: u64::try_from(block_number).unwrap(),
            hash: format!("0x{}", "a".repeat(64)),
            parent_hash: format!("0x{}", "b".repeat(64)),
            timestamp: 0x65a0,
            miner: format!("0x{}", "c".repeat(40)),
            gas_limit: 30_000_000,
            gas_used: 21_000,
            transaction_count: 1,
            transactions: vec![BlockTransaction {
                hash: format!("0x{}", "d".repeat(64)),
                from_address: format!("0x{}", "e".repeat(40)),
                to_address: Some(format!("0x{}", "f".repeat(40))),
                value: format!("0x{}", "f".repeat(64)),
                gas: "0x5208".into(),
                gas_price: Some("0x3b9aca00".into()),
                max_fee_per_gas: Some("0x77359400".into()),
                max_priority_fee_per_gas: Some("0x3b9aca00".into()),
                input: Some("0x".into()),
                transaction_type: Some("0x2".into()),
                nonce: 2,
                transaction_index: 0,
            }],
        };

        persist_block(&pool, &block).await.unwrap();
        persist_block(&pool, &block).await.unwrap();

        let stored_count = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM ethereum_block_transactions WHERE block_number = $1",
        )
        .bind(block_number)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(stored_count, 1);

        let mut replacement = block.clone();
        replacement.hash = format!("0x{}", "9".repeat(64));
        replacement.transactions[0].hash = format!("0x{}", "8".repeat(64));
        persist_block(&pool, &replacement).await.unwrap();

        let stored_hash = sqlx::query_scalar::<_, String>(
            "SELECT block_hash FROM ethereum_blocks WHERE block_number = $1",
        )
        .bind(block_number)
        .fetch_one(&pool)
        .await
        .unwrap();
        let stored_tx_hash = sqlx::query_scalar::<_, String>(
            "SELECT transaction_hash FROM ethereum_block_transactions WHERE block_number = $1",
        )
        .bind(block_number)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(stored_hash, replacement.hash);
        assert_eq!(stored_tx_hash, replacement.transactions[0].hash);

        let stored_value = sqlx::query_scalar::<_, String>(
            "SELECT value FROM ethereum_block_transactions WHERE block_number = $1",
        )
        .bind(block_number)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(stored_value, replacement.transactions[0].value);

        sqlx::query("DELETE FROM ethereum_blocks WHERE block_number = $1")
            .bind(block_number)
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    }
}
}
