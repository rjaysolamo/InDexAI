use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Serialize;

use crate::{
    indexer::blocks::{BlockNotFound, index_block, persist_block},
};

use super::{error::ApiError, transactions::TransactionApiState};

const MAX_BLOCK_RANGE: u64 = 100;

#[derive(Debug, Serialize)]
pub struct FailedBlock {
    pub block_number: u64,
    pub reason: &'static str,
}

#[derive(Debug, Serialize)]
pub struct EthereumBlockRangeIndexResponse {
    pub from_block: u64,
    pub to_block: u64,
    pub requested_count: u64,
    pub indexed_count: u64,
    pub failed_blocks: Vec<FailedBlock>,
    pub status: &'static str,
    pub message: &'static str,
}

pub async fn index_ethereum_block_range(
    State(state): State<TransactionApiState>,
    Path((from_block, to_block)): Path<(u64, u64)>,
) -> Result<Json<EthereumBlockRangeIndexResponse>, ApiError> {
    if from_block > to_block || to_block - from_block >= MAX_BLOCK_RANGE {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Choose an ordered range containing between 1 and 100 blocks.".into(),
        ));
    }

    let pool = state.pool.as_ref().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Ethereum indexed block storage is unavailable.".into(),
        )
    })?;

    let requested_count = to_block - from_block + 1;
    let mut indexed_count = 0;
    let mut failed_blocks = Vec::new();

    for block_number in from_block..=to_block {
        match index_block(&state.rpc, block_number).await {
            Ok(block) => match persist_block(pool, &block).await {
                Ok(()) => indexed_count += 1,
                Err(_) => failed_blocks.push(FailedBlock {
                    block_number,
                    reason: "persistence_error",
                }),
            },
            Err(error) if error.downcast_ref::<BlockNotFound>().is_some() => {
                failed_blocks.push(FailedBlock {
                    block_number,
                    reason: "block_not_found",
                });
            }
            Err(_) => failed_blocks.push(FailedBlock {
                block_number,
                reason: "provider_error",
            }),
        }
    }

    let status = if failed_blocks.is_empty() {
        "complete"
    } else {
        "partial"
    };
    let message = if failed_blocks.is_empty() {
        "Ethereum block range indexed successfully."
    } else {
        "Ethereum block range indexing finished with gaps. Retry the failed block numbers."
    };

    Ok(Json(EthereumBlockRangeIndexResponse {
        from_block,
        to_block,
        requested_count,
        indexed_count,
        failed_blocks,
        status,
        message,
    }))
}

#[cfg(test)]
mod tests {
    use super::MAX_BLOCK_RANGE;

    #[test]
    fn range_limit_is_one_hundred_inclusive_blocks() {
        assert_eq!(100 - 1 + 1, MAX_BLOCK_RANGE);
        assert!(101 - 1 >= MAX_BLOCK_RANGE);
    }
}
