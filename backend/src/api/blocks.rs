use crate::{
    indexer::blocks::{Block, BlockNotFound, index_block, persist_block},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};

use super::{
    error::ApiError,
    transactions::TransactionApiState,
};

pub async fn get_block(
    State(state): State<TransactionApiState>,
    Path(block_number): Path<u64>,
) -> Result<Json<Block>, ApiError> {
    match index_block(&state.rpc, block_number).await {
        Ok(block) => {
            if let Some(pool) = &state.pool {
                persist_block(pool, &block).await.map_err(|_| {
                    ApiError(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Unable to persist the retrieved Ethereum block.".into(),
                    )
                })?;
            }
            Ok(Json(block))
        },
        Err(error) if error.downcast_ref::<BlockNotFound>().is_some() => Err(ApiError(
            StatusCode::NOT_FOUND,
            "Ethereum block not found. The provider may not retain this block.".into(),
        )),
        Err(_) => Err(ApiError(
            StatusCode::BAD_GATEWAY,
            "Ethereum block provider request failed. Please try again.".into(),
        )),
    }
}
