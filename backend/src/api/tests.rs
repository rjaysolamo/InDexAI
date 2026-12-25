use super::{
    address_transactions::get_address_transactions_handler,
    blocks::get_block,
    error::ApiError,
    ethereum_block_range_indexer::index_ethereum_block_range,
    ethereum_address_transactions::{
        EthereumAddressTransactionsQuery, get_ethereum_address_transactions,
    },
    logs::{get_fund_flow, get_logs},
    transactions::{TransactionApiState, get_transaction_handler},
};
use crate::{rpc::RpcClient, scan_erc20};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::post,
};
use serde_json::json;

async fn provider(result: serde_json::Value) -> (TransactionApiState, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().route(
        "/",
        post(move || {
            let result = result.clone();
            async move { Json(result) }
        }),
    );
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (
        TransactionApiState {
            rpc: RpcClient::new(url),
            pool: None,
        },
        task,
    )
}

fn sample_block() -> serde_json::Value {
    json!({
        "number": "0x1",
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
            "nonce": "0x2",
            "transactionIndex": "0x0"
        }]
    })
}

#[tokio::test]
async fn provider_failures_are_errors_not_empty_successes() {
    let (state, task) =
        provider(json!({"error":{"code":-32000,"message":"provider failure"}})).await;
    let hash = format!("0x{}", "1".repeat(64));
    assert_eq!(
        get_transaction_handler(State(state.clone()), Path(hash.clone()))
            .await
            .into_response()
            .status(),
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(
        get_block(State(state.clone()), Path(1))
            .await
            .into_response()
            .status(),
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(
        get_logs(State(state.clone()), Path(hash.clone()))
            .await
            .into_response()
            .status(),
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(
        get_fund_flow(State(state.clone()), Path(hash))
            .await
            .into_response()
            .status(),
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(
        get_address_transactions_handler(
            State(state.clone()),
            Path(format!("0x{}", "1".repeat(40)))
        )
        .await
        .into_response()
        .status(),
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(
        scan_erc20(State(state), Path((1, 1)))
            .await
            .into_response()
            .status(),
        StatusCode::BAD_GATEWAY
    );
    task.abort();
}

#[tokio::test]
async fn missing_transaction_is_distinct_from_provider_failure() {
    let (state, task) = provider(json!({"result":null})).await;
    let response = get_transaction_handler(State(state), Path(format!("0x{}", "1".repeat(64))))
        .await
        .into_response();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(body["transaction"].is_null());
    assert_eq!(body["message"], "Transaction not found.");
    task.abort();
}

#[tokio::test]
async fn block_endpoint_returns_metadata_and_full_transactions() {
    let (state, task) = provider(json!({"result":sample_block()})).await;
    let response = get_block(State(state), Path(1)).await.into_response();

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 16_384)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(body["block_number"], 1);
    assert_eq!(body["transaction_count"], 1);
    assert_eq!(body["transactions"][0]["nonce"], 2);
    assert_eq!(
        body["transactions"][0]["hash"],
        format!("0x{}", "d".repeat(64))
    );
    task.abort();
}

#[tokio::test]
async fn missing_block_returns_not_found() {
    let (state, task) = provider(json!({"result":null})).await;
    let response = get_block(State(state), Path(1)).await.into_response();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    task.abort();
}

#[tokio::test]
async fn malformed_block_response_returns_bad_gateway() {
    let (state, task) = provider(json!({"result":{"number":"0x1"}})).await;
    let response = get_block(State(state), Path(1)).await.into_response();

    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    task.abort();
}

#[tokio::test]
async fn empty_scan_is_a_success_and_invalid_ranges_are_rejected() {
    let (state, task) = provider(json!({"result":[]})).await;
    let response = scan_erc20(State(state.clone()), Path((0, 99)))
        .await
        .into_response();
    assert_eq!(response.status(), StatusCode::OK);
    for range in [(2, 1), (0, 100), (0, u64::MAX)] {
        assert_eq!(
            scan_erc20(State(state.clone()), Path(range))
                .await
                .into_response()
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    task.abort();
}

#[tokio::test]
async fn error_response_does_not_expose_provider_details() {
    let response =
        ApiError::from(anyhow::anyhow!("https://provider.test/private-key")).into_response();
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    assert!(!String::from_utf8_lossy(&body).contains("private-key"));
}

#[tokio::test]
async fn ethereum_address_history_rejects_invalid_addresses_before_database_access() {
    let (state, task) = provider(json!({})).await;
    let response = get_ethereum_address_transactions(
        State(state),
        Path("not-an-address".to_owned()),
        Query(EthereumAddressTransactionsQuery {
            limit: None,
            offset: None,
        }),
    )
    .await
    .into_response();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    task.abort();
}

#[tokio::test]
async fn ethereum_address_history_requires_database_storage() {
    let (state, task) = provider(json!({})).await;
    let response = get_ethereum_address_transactions(
        State(state),
        Path(format!("0x{}", "a".repeat(40))),
        Query(EthereumAddressTransactionsQuery {
            limit: None,
            offset: None,
        }),
    )
    .await
    .into_response();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    task.abort();
}

#[tokio::test]
async fn ethereum_block_range_indexer_rejects_invalid_ranges_before_database_access() {
    let (state, task) = provider(json!({})).await;

    for range in [(10, 9), (0, 100)] {
        let response = index_ethereum_block_range(State(state.clone()), Path(range))
            .await
            .into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    task.abort();
}

#[tokio::test]
async fn ethereum_block_range_indexer_requires_database_storage() {
    let (state, task) = provider(json!({})).await;
    let response = index_ethereum_block_range(State(state.clone()), Path((1, 1)))
        .await
        .into_response();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

    let maximum_range = index_ethereum_block_range(State(state), Path((0, 99)))
        .await
        .into_response();
    assert_eq!(maximum_range.status(), StatusCode::SERVICE_UNAVAILABLE);
    task.abort();
}
