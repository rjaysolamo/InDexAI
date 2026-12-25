use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use super::{error::ApiError, transactions::TransactionApiState};

const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 100;

#[derive(Debug, Deserialize)]
pub struct EthereumAddressTransactionsQuery {
    pub limit: Option<u32>,
    pub offset: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct EthereumAddressTransaction {
    pub hash: String,
    pub block_number: i64,
    pub block_timestamp: i64,
    pub transaction_index: i32,
    pub from_address: String,
    pub to_address: Option<String>,
    pub value: String,
    pub gas: String,
    pub gas_price: Option<String>,
    pub max_fee_per_gas: Option<String>,
    pub max_priority_fee_per_gas: Option<String>,
    pub input: Option<String>,
    pub transaction_type: Option<String>,
    pub nonce: i64,
}

#[derive(Debug, Serialize)]
pub struct EthereumAddressTransactionsResponse {
    pub address: String,
    pub transactions: Vec<EthereumAddressTransaction>,
    pub total_count: i64,
    pub limit: u32,
    pub offset: u64,
    pub message: &'static str,
    pub coverage_notice: &'static str,
}

pub async fn get_ethereum_address_transactions(
    State(state): State<TransactionApiState>,
    Path(address): Path<String>,
    Query(query): Query<EthereumAddressTransactionsQuery>,
) -> Result<Json<EthereumAddressTransactionsResponse>, ApiError> {
    if !is_ethereum_address(&address) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid Ethereum address.".into(),
        ));
    }

    let limit = query.limit.unwrap_or(DEFAULT_LIMIT);
    let offset = query.offset.unwrap_or(0);
    if !(1..=MAX_LIMIT).contains(&limit) || offset > i64::MAX as u64 {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Pagination requires a limit from 1 to 100 and a valid offset.".into(),
        ));
    }

    let pool = state.pool.as_ref().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Ethereum indexed transaction storage is unavailable.".into(),
        )
    })?;

    let rows = sqlx::query(
        "SELECT transaction_hash, block_number, block_timestamp, transaction_index,
                from_address, to_address, value, gas, gas_price, max_fee_per_gas,
                max_priority_fee_per_gas, input, transaction_type, nonce
         FROM (
             SELECT tx.transaction_hash, tx.block_number, block.timestamp AS block_timestamp,
                    tx.transaction_index, tx.from_address, tx.to_address, tx.value, tx.gas,
                    tx.gas_price, tx.max_fee_per_gas, tx.max_priority_fee_per_gas,
                    tx.input, tx.transaction_type, tx.nonce
             FROM ethereum_block_transactions AS tx
             INNER JOIN ethereum_blocks AS block ON block.block_number = tx.block_number
             WHERE lower(tx.from_address) = lower($1)
                OR lower(tx.to_address) = lower($1)
         ) AS address_transactions
         ORDER BY block_number DESC, transaction_index DESC
         LIMIT $2 OFFSET $3",
    )
    .bind(&address)
    .bind(i64::from(limit))
    .bind(i64::try_from(offset).map_err(|_| {
        ApiError(StatusCode::BAD_REQUEST, "Invalid pagination offset.".into())
    })?)
    .fetch_all(pool)
    .await
    .map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Unable to read indexed Ethereum transactions.".into(),
        )
    })?;

    let total_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM ethereum_block_transactions
         WHERE lower(from_address) = lower($1)
            OR lower(to_address) = lower($1)",
    )
    .bind(&address)
    .fetch_one(pool)
    .await
    .map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Unable to count indexed Ethereum transactions.".into(),
        )
    })?;
    let transactions = rows
        .into_iter()
        .map(|row| EthereumAddressTransaction {
            hash: row.get("transaction_hash"),
            block_number: row.get("block_number"),
            block_timestamp: row.get("block_timestamp"),
            transaction_index: row.get("transaction_index"),
            from_address: row.get("from_address"),
            to_address: row.get("to_address"),
            value: row.get("value"),
            gas: row.get("gas"),
            gas_price: row.get("gas_price"),
            max_fee_per_gas: row.get("max_fee_per_gas"),
            max_priority_fee_per_gas: row.get("max_priority_fee_per_gas"),
            input: row.get("input"),
            transaction_type: row.get("transaction_type"),
            nonce: row.get("nonce"),
        })
        .collect();

    Ok(Json(EthereumAddressTransactionsResponse {
        address,
        transactions,
        total_count,
        limit,
        offset,
        message: if total_count == 0 {
            "No indexed Ethereum transactions found for this address."
        } else {
            "Indexed Ethereum address transactions retrieved."
        },
        coverage_notice: "Results include only blocks already persisted by InDexAI. They do not represent complete wallet history unless the relevant block range has been indexed.",
    }))
}

fn is_ethereum_address(address: &str) -> bool {
    address.len() == 42
        && address.starts_with("0x")
        && address[2..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::is_ethereum_address;

    #[test]
    fn validates_ethereum_address_shape() {
        assert!(is_ethereum_address(&format!("0x{}", "a".repeat(40))));
        assert!(is_ethereum_address(&format!("0x{}", "A1".repeat(20))));
        assert!(!is_ethereum_address("0x1234"));
        assert!(!is_ethereum_address(&format!("0x{}g", "a".repeat(40))));
        assert!(!is_ethereum_address(&format!("1x{}", "a".repeat(40))));
    }
}
