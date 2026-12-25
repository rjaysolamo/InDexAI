use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;

use crate::rpc::RpcClient;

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
    use super::parse_block;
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
}
