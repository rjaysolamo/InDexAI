use crate::{
    indexer::blocks::{Block, BlockNotFound, index_block},
    rpc::RpcClient,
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
        Ok(block) => Ok(Json(block)),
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
