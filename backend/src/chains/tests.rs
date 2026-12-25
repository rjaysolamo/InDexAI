use super::*;
use axum::{
    extract::{Request, State},
    response::IntoResponse,
    routing::any,
};
use serde_json::json;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Mock {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    fail: bool,
    override_response: Option<(StatusCode, Value)>,
    response_sequence: Arc<Mutex<Vec<(StatusCode, Value)>>>,
    authorizations: Arc<Mutex<Vec<Option<String>>>>,
}
async fn respond(State(state): State<Mock>, request: Request) -> axum::response::Response {
    let path = request.uri().path().to_string();
    state.authorizations.lock().unwrap().push(
        request
            .headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned),
    );
    let bytes = axum::body::to_bytes(request.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    state
        .calls
        .lock()
        .unwrap()
        .push((path.clone(), body.clone()));
    let next_response = {
        let mut responses = state.response_sequence.lock().unwrap();
        if responses.is_empty() {
            None
        } else {
            Some(responses.remove(0))
        }
    };
    if let Some((status, value)) = next_response {
        return (status, Json(value)).into_response();
    }
    if let Some((status, value)) = state.override_response {
        return (status, Json(value)).into_response();
    }
    if state.fail {
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({"private":"provider-secret"})),
        )
            .into_response();
    }
    let hash = "a".repeat(64);
    let result = match body["method"].as_str() {
        Some("getSlot") => json!(123),
        Some("getBalance") => json!({"value":1234567890}),
        Some("getSignaturesForAddress") => {
            json!([{"signature":"1".repeat(64),"slot":123,"err":null}])
        }
        Some("getTransaction") => json!({"slot":123,"meta":{"err":null,"fee":5000}}),
        Some("getBlock") => json!({"blockhash":"finalized-block-hash"}),
        Some("getblockchaininfo") => json!({"blocks":123}),
        Some("validateaddress" | "z_validateaddress") => {
            json!({"isvalid":true,"ismine":true,"private_wallet_metadata":"DO_NOT_EXPOSE"})
        }
        Some("z_listunifiedreceivers") => json!({"orchard":"u1receiver"}),
        Some("getrawtransaction") => {
            json!({"txid":hash,"confirmations":3,"vout":[],"blockhash":"b".repeat(64)})
        }
        _ => Value::Null,
    };
    if body.get("method").is_some() {
        return Json(json!({"result":result})).into_response();
    }
    let result = match path.as_str() {
        "/blocks/tip/height" => json!(123),
        "/get_info" => json!({"height":123,"status":"OK"}),
        "/get_transactions" => {
            json!({"status":"OK","txs":[{"tx_hash":hash,"in_pool":false,"block_height":123,"confirmations":3,"as_json":"{\"rct_signatures\":{\"type\":6}}"}]})
        }
        p if p.starts_with("/transactions/by_hash/") => {
            json!({"hash":format!("0x{hash}"),"type":"user_transaction","success":true,"version":"123","gas_used":"42","sender":"0x1"})
        }
        p if p.ends_with("/txs") => {
            json!([{"txid":hash,"status":{"confirmed":true,"block_height":123}}])
        }
        p if p.starts_with("/address/") => {
            json!({"chain_stats":{"funded_txo_sum":123456789,"spent_txo_sum":0},"mempool_stats":{"funded_txo_sum":0,"spent_txo_sum":10}})
        }
        p if p.starts_with("/tx/") => {
            json!({"txid":hash,"fee":1234,"vin":[{}],"vout":[{}],"status":{"confirmed":true,"block_height":123}})
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    Json(result).into_response()
}
async fn mock(fail: bool) -> (Provider, Mock, tokio::task::JoinHandle<()>) {
    start_mock(Mock {
        fail,
        ..Default::default()
    })
    .await
}
async fn start_mock(state: Mock) -> (Provider, Mock, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new()
        .route("/", any(respond))
        .route("/{*path}", any(respond))
        .with_state(state.clone());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Provider::new(Some(url), None), state, task)
}
#[test]
fn shared_identifier_contract() {
    let cases: Value =
        serde_json::from_str(include_str!("../../../data/chain-targets.json")).unwrap();
    for case in cases.as_array().unwrap() {
        if case["chain"] == "ethereum" {
            continue;
        }
        let chain = Chain::parse(case["chain"].as_str().unwrap()).unwrap();
        assert_eq!(
            valid_target(
                chain,
                case["kind"].as_str().unwrap(),
                case["value"].as_str().unwrap()
            ),
            case["valid"].as_bool().unwrap(),
            "{}",
            case
        );
    }
}
#[tokio::test]
async fn all_connections_and_transactions_use_expected_protocols() {
    let (p, state, task) = mock(false).await;
    for chain in Chain::ALL {
        assert_eq!(adapters::status(chain, &p).await.unwrap(), "123");
        let hash = match chain {
            Chain::Solana => "1".repeat(64),
            _ => "a".repeat(64),
        };
        let result = adapters::lookup_with_cluster(chain, "transaction", &hash, &p, "mainnet-beta")
            .await
            .unwrap();
        assert_eq!(result.chain, chain.slug());
        assert!(!result.fields.is_empty());
        assert!(!result.public_data.is_empty());
    }
    let calls = state.calls.lock().unwrap();
    assert!(calls.iter().any(|(_, v)| v["method"] == "getTransaction"
        && v["params"][1]["maxSupportedTransactionVersion"] == 1));
    assert!(calls.iter().any(|(path, v)| path == "/get_transactions"
        && v["decode_as_json"] == true
        && v["prune"] == true));
    task.abort();
}
#[tokio::test]
async fn public_address_balances_are_exact_and_private_data_is_not_invented() {
    let (p, state, task) = mock(false).await;
    for (chain, target, balance) in [
        (
            Chain::Solana,
            "11111111111111111111111111111111",
            "1.23456789 SOL",
        ),
        (
            Chain::Bitcoin,
            "1BoatSLRHtKNngkdXEeobR76b53LETtpyT",
            "1.23456789 BTC",
        ),
    ] {
        let result = adapters::lookup_with_cluster(chain, "address", target, &p, "mainnet-beta")
            .await
            .unwrap();
        assert!(result.fields.iter().any(|f| f.value == balance));
        assert_eq!(result.transactions.len(), 1);
        if chain == Chain::Bitcoin {
            assert!(result.fields.iter().any(|f| f.value == "-0.0000001 BTC"));
        }
    }
    let zcash =
        adapters::lookup_with_cluster(Chain::Zcash, "address", "t1test", &p, "mainnet-beta")
            .await
            .unwrap();
    assert!(!zcash.public_data.contains("DO_NOT_EXPOSE"));
    assert!(!zcash.public_data.contains("ismine"));
    let count = state.calls.lock().unwrap().len();
    let monero =
        adapters::lookup_with_cluster(Chain::Monero, "address", "4test", &p, "mainnet-beta")
            .await
            .unwrap();
    assert_eq!(
        state.calls.lock().unwrap().len(),
        count,
        "Monero address must not be sent to daemon"
    );
    assert!(monero.transactions.is_empty());
    assert_eq!(monero.public_data, "null");
    assert!(monero.fields.iter().all(|f| f.value != "0 XMR"));
    task.abort();
}
#[tokio::test]
async fn failures_do_not_leak_secrets_and_unconfigured_provider_is_explicit() {
    let (p, _, task) = mock(true).await;
    for chain in Chain::ALL {
        let error = adapters::status(chain, &p).await.unwrap_err();
        assert_eq!(error.0, StatusCode::BAD_GATEWAY);
        assert!(!error.1.contains("provider-secret"));
    }
    let error = adapters::status(Chain::Zcash, &Provider::new(None, None))
        .await
        .unwrap_err();
    assert_eq!(error.0, StatusCode::SERVICE_UNAVAILABLE);
    task.abort();
}

#[tokio::test]
async fn missing_and_malformed_data_are_distinguished_from_empty_balances() {
    for (chain, body, expected) in [
        (Chain::Solana, json!({"result":null}), StatusCode::NOT_FOUND),
        (
            Chain::Zcash,
            json!({"error":{"code":-5,"message":"private detail"}}),
            StatusCode::NOT_FOUND,
        ),
        (
            Chain::Monero,
            json!({"status":"OK","missed_tx":["a".repeat(64)]}),
            StatusCode::NOT_FOUND,
        ),
        (
            Chain::Bitcoin,
            json!({"invalid":true}),
            StatusCode::BAD_GATEWAY,
        ),
    ] {
        let (p, _, task) = start_mock(Mock {
            override_response: Some((StatusCode::OK, body)),
            ..Default::default()
        })
        .await;
        let error = adapters::lookup_with_cluster(
            chain,
            "transaction",
            &"a".repeat(64),
            &p,
            "mainnet-beta",
        )
        .await
        .err()
        .unwrap();
        assert_eq!(error.0, expected);
        assert!(!error.1.contains("private detail"));
        task.abort();
    }
}

#[tokio::test]
async fn solana_transaction_retries_transient_provider_failures_and_supports_v1() {
    let success = json!({"result": {
        "slot": 123,
        "meta": {"err": null, "fee": 5000},
        "transaction": {"message": {"accountKeys": ["FeePayer"]}}
    }});
    let (provider, state, task) = start_mock(Mock {
        response_sequence: Arc::new(Mutex::new(vec![
            (
                StatusCode::BAD_GATEWAY,
                json!({"error": {"code": -32000, "message": "temporary"}}),
            ),
            (StatusCode::OK, success),
        ])),
        ..Default::default()
    })
    .await;

    let result = adapters::lookup_with_cluster(
        Chain::Solana,
        "transaction",
        &"1".repeat(64),
        &provider,
        "mainnet-beta",
    )
    .await
    .unwrap();

    assert!(result.fields.iter().any(|field| field.label == "Slot"));
    let calls = state.calls.lock().unwrap();
    let transaction_calls: Vec<_> = calls
        .iter()
        .filter(|(_, body)| body["method"] == "getTransaction")
        .collect();
    assert_eq!(transaction_calls.len(), 2);
    assert!(
        transaction_calls
            .iter()
            .all(|(_, body)| { body["params"][1]["maxSupportedTransactionVersion"] == 1 })
    );

    task.abort();
}

#[tokio::test]
async fn solana_delayed_transaction_response_recovers_after_null_result() {
    let success = json!({"result": {
        "slot": 123,
        "meta": {"err": null, "fee": 5000, "preTokenBalances": [], "postTokenBalances": []},
        "transaction": {
            "signatures": ["1".repeat(64)],
            "message": {"accountKeys": ["FeePayer"], "instructions": []}
        }
    }});
    let (provider, state, task) = start_mock(Mock {
        response_sequence: Arc::new(Mutex::new(vec![
            (StatusCode::OK, json!({"result": null})),
            (StatusCode::OK, success),
        ])),
        ..Default::default()
    })
    .await;

    let result = adapters::lookup_with_cluster(
        Chain::Solana,
        "transaction",
        &"1".repeat(64),
        &provider,
        "mainnet-beta",
    )
    .await
    .unwrap();

    assert!(result.fields.iter().any(|field| field.label == "Slot"));
    assert_eq!(
        state.calls.lock().unwrap().len(),
        2,
        "a delayed transaction should recover within the bounded retry window"
    );
    task.abort();
}

#[tokio::test]
async fn solana_partial_metadata_is_reported_without_inventing_zero_transfers() {
    let (provider, _, task) = start_mock(Mock {
        override_response: Some((
            StatusCode::OK,
            json!({"result": {
                "slot": 123,
                "meta": {"err": null},
                "transaction": {"message": {"accountKeys": ["FeePayer"]}}
            }}),
        )),
        ..Default::default()
    })
    .await;

    let result = adapters::lookup_with_cluster(
        Chain::Solana,
        "transaction",
        &"1".repeat(64),
        &provider,
        "mainnet-beta",
    )
    .await
    .unwrap();

    assert!(result.transactions.is_empty());
    assert!(result.notices.iter().any(|notice| {
        notice.contains("Partial transaction metadata")
            && notice.contains("preTokenBalances")
            && notice.contains("not interpreted as zero")
    }));
    task.abort();
}

#[tokio::test]
async fn solana_malformed_provider_payloads_are_classified_without_retrying() {
    for body in [
        json!({"unexpected": "missing result and error"}),
        json!({"result": {"slot": "not-a-slot"}}),
        json!({"result": {
            "slot": 123,
            "meta": {"err": null, "preTokenBalances": "not-an-array"}
        }}),
    ] {
        let (provider, state, task) = start_mock(Mock {
            override_response: Some((StatusCode::OK, body)),
            ..Default::default()
        })
        .await;

        let error = adapters::lookup_with_cluster(
            Chain::Solana,
            "transaction",
            &"1".repeat(64),
            &provider,
            "mainnet-beta",
        )
        .await
        .err()
        .unwrap();

        assert_eq!(error.0, StatusCode::BAD_GATEWAY);
        assert_eq!(error.1, MALFORMED_PROVIDER_MESSAGE);
        assert_eq!(
            state.calls.lock().unwrap().len(),
            1,
            "malformed payloads must not be retried as transient provider failures"
        );
        task.abort();
    }
}

#[tokio::test]
async fn solana_missing_transaction_is_retried_before_returning_not_found() {
    let (provider, state, task) = start_mock(Mock {
        override_response: Some((StatusCode::OK, json!({"result": null}))),
        ..Default::default()
    })
    .await;

    let error = adapters::lookup_with_cluster(
        Chain::Solana,
        "transaction",
        &"1".repeat(64),
        &provider,
        "mainnet-beta",
    )
    .await
    .err()
    .unwrap();

    assert_eq!(error.0, StatusCode::NOT_FOUND);
    assert_eq!(
        state.calls.lock().unwrap().len(),
        3,
        "missing metadata should receive the bounded retry count"
    );
    task.abort();
}

#[tokio::test]
async fn solana_pruned_and_unsupported_transaction_responses_are_classified() {
    for (code, expected) in [
        (-32011, StatusCode::GONE),
        (-32001, StatusCode::GONE),
        (-32015, StatusCode::NOT_IMPLEMENTED),
    ] {
        let (provider, _, task) = start_mock(Mock {
            override_response: Some((
                StatusCode::OK,
                json!({"error": {"code": code, "message": "provider detail"}}),
            )),
            ..Default::default()
        })
        .await;

        let error = adapters::lookup_with_cluster(
            Chain::Solana,
            "transaction",
            &"1".repeat(64),
            &provider,
            "mainnet-beta",
        )
        .await
        .err()
        .unwrap();

        assert_eq!(error.0, expected);
        assert!(!error.1.contains("provider detail"));
        task.abort();
    }
}

#[tokio::test]
async fn zcash_unified_validation_and_basic_auth_use_node_contract() {
    let (p, state, task) = mock(false).await;
    let p = Provider::new(
        p.url,
        Some(("fixture-user".into(), "fixture-password".into())),
    );
    let target = format!("u1{}", "q".repeat(200));
    let result =
        adapters::lookup_with_cluster(Chain::Zcash, "address", &target, &p, "mainnet-beta")
            .await
            .unwrap();
    assert!(result.public_data.contains("isvalid"));
    assert!(!result.public_data.contains("fixture-password"));
    assert!(
        state
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|(_, v)| v["method"] == "z_listunifiedreceivers" && v["params"][0] == target)
    );
    assert_eq!(
        state.authorizations.lock().unwrap()[0].as_deref(),
        Some("Basic Zml4dHVyZS11c2VyOmZpeHR1cmUtcGFzc3dvcmQ=")
    );
    task.abort();
}

#[tokio::test]
async fn invalid_identifiers_are_rejected_before_any_provider_request() {
    let (p, state, task) = mock(false).await;
    let connections = Connections {
        providers: Chain::ALL.into_iter().map(|c| (c, p.clone())).collect(),
        pool: None,
        solana_cluster: "mainnet-beta".into(),
    };
    let response = lookup(
        State(connections.clone()),
        Path(("solana".into(), "address".into(), "bad/path".into())),
    )
    .await
    .into_response();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = lookup(
        State(connections),
        Path(("unknown".into(), "address".into(), "0x1".into())),
    )
    .await
    .into_response();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(state.calls.lock().unwrap().is_empty());
    task.abort();
}

#[test]
fn solana_native_transfers_include_outer_and_inner_successful_instructions() {
    let transaction = json!({
        "meta": {
            "err": null,
            "innerInstructions": [{
                "index": 0,
                "instructions": [{
                    "program": "system",
                    "parsed": {"type": "transfer", "info": {
                        "source": "InnerSource",
                        "destination": "InnerDestination",
                        "lamports": 250000000
                    }}
                }]
            }]
        },
        "transaction": {"message": {"instructions": [{
            "program": "system",
            "parsed": {"type": "transfer", "info": {
                "source": "Source",
                "destination": "Destination",
                "lamports": 1234567890
            }}
        }]}}
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));
    adapters::append_solana_native_transfers(&mut lookup, &transaction).unwrap();
    let transfers: Vec<_> = lookup
        .fields
        .iter()
        .filter(|field| field.label == "Executed native SOL transfer")
        .map(|field| field.value.as_str())
        .collect();
    assert_eq!(transfers.len(), 2);
    assert!(
        transfers
            .iter()
            .any(|value| value.contains("Source") && value.contains("1.23456789 SOL"))
    );
    assert!(
        transfers
            .iter()
            .any(|value| value.contains("InnerSource") && value.contains("0.25 SOL"))
    );
}

#[test]
fn solana_failed_transactions_do_not_report_attempted_native_transfers() {
    let transaction = json!({
        "meta": {"err": {"InstructionError": [0, "Custom"]}},
        "transaction": {"message": {"instructions": [{
            "program": "system",
            "parsed": {"type": "transfer", "info": {
                "source": "Source", "destination": "Destination", "lamports": 1000000000
            }}
        }]}}
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));
    adapters::append_solana_native_transfers(&mut lookup, &transaction).unwrap();
    assert!(
        lookup
            .fields
            .iter()
            .all(|field| field.label != "Executed native SOL transfer")
    );
}

#[test]
fn solana_token_balance_deltas_preserve_raw_precision_and_account_context() {
    let transaction = json!({
        "meta": {
            "preTokenBalances": [
                {"accountIndex": 2, "mint": "MintA", "owner": "WalletA",
                 "uiTokenAmount": {"amount": "1000001", "decimals": 6}},
                {"accountIndex": 3, "mint": "MintB", "owner": "WalletA",
                 "uiTokenAmount": {"amount": "900", "decimals": 2}}
            ],
            "postTokenBalances": [
                {"accountIndex": 2, "mint": "MintA", "owner": "WalletA",
                 "uiTokenAmount": {"amount": "2250001", "decimals": 6}},
                {"accountIndex": 4, "mint": "MintC", "owner": "WalletA",
                 "uiTokenAmount": {"amount": "125", "decimals": 2}}
            ]
        }
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    adapters::append_solana_token_balance_changes(&mut lookup, &transaction).unwrap();

    let values: Vec<_> = lookup
        .fields
        .iter()
        .map(|field| field.value.as_str())
        .collect();
    assert!(values.iter().any(|value| value.contains("MintA")
        && value.contains("account index 2")
        && value.contains("+1.25")));
    assert!(values.iter().any(|value| value.contains("MintB")
        && value.contains("account index 3")
        && value.contains("-9")));
    assert!(values.iter().any(|value| value.contains("MintC")
        && value.contains("account index 4")
        && value.contains("+1.25")));
    assert!(
        lookup
            .notices
            .iter()
            .any(|notice| notice.contains("not proof of direct transfers"))
    );
}

#[test]
fn solana_token_balance_deltas_preserve_zero_decimals_and_maximum_raw_amount() {
    let transaction = json!({
        "meta": {
            "preTokenBalances": [{
                "accountIndex": 1,
                "mint": "MintZero",
                "uiTokenAmount": {"amount": "0", "decimals": 0}
            }],
            "postTokenBalances": [{
                "accountIndex": 1,
                "mint": "MintZero",
                "uiTokenAmount": {"amount": "18446744073709551615", "decimals": 0}
            }]
        }
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    adapters::append_solana_token_balance_changes(&mut lookup, &transaction).unwrap();

    assert!(lookup.fields.iter().any(|field| {
        field.value.contains("MintZero") && field.value.contains("+18446744073709551615")
    }));
}

#[test]
fn solana_token_balance_deltas_reject_conflicting_decimals_for_a_mint() {
    let transaction = json!({
        "meta": {
            "preTokenBalances": [{
                "accountIndex": 1,
                "mint": "MintA",
                "uiTokenAmount": {"amount": "10", "decimals": 6}
            }],
            "postTokenBalances": [{
                "accountIndex": 2,
                "mint": "MintA",
                "uiTokenAmount": {"amount": "20", "decimals": 9}
            }]
        }
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    assert!(adapters::append_solana_token_balance_changes(&mut lookup, &transaction).is_err());
}

#[test]
fn solana_token_balance_deltas_reject_malformed_or_ambiguous_provider_data() {
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));
    let malformed = json!({
        "meta": {
            "preTokenBalances": [],
            "postTokenBalances": [{
                "accountIndex": 1,
                "mint": "MintA",
                "uiTokenAmount": {"amount": "not-an-integer", "decimals": 6}
            }]
        }
    });
    assert!(adapters::append_solana_token_balance_changes(&mut lookup, &malformed).is_err());

    let duplicate = json!({
        "meta": {
            "preTokenBalances": [],
            "postTokenBalances": [
                {"accountIndex": 1, "mint": "MintA", "uiTokenAmount": {"amount": "1", "decimals": 0}},
                {"accountIndex": 1, "mint": "MintA", "uiTokenAmount": {"amount": "2", "decimals": 0}}
            ]
        }
    });
    assert!(adapters::append_solana_token_balance_changes(&mut lookup, &duplicate).is_err());
}

#[test]
fn solana_parsed_token_transfers_include_top_level_and_inner_instructions() {
    let transaction = json!({
        "slot": 42,
        "transaction": {
            "signatures": ["signature"],
            "message": {
                "accountKeys": ["InnerSource", "InnerDestination"],
                "instructions": [{
                    "program": "spl-token",
                    "parsed": {
                        "type": "transferChecked",
                        "info": {
                            "source": "SourceAccount",
                            "destination": "DestinationAccount",
                            "mint": "TokenMint",
                            "tokenAmount": {"amount": "123456789", "decimals": 6}
                        }
                    }
                }]
            }
        },
        "meta": {
            "err": null,
            "preTokenBalances": [{
                "accountIndex": 0,
                "mint": "InnerMint",
                "uiTokenAmount": {"amount": "100", "decimals": 9}
            }],
            "postTokenBalances": [{
                "accountIndex": 1,
                "mint": "InnerMint",
                "uiTokenAmount": {"amount": "9007199254741093", "decimals": 9}
            }],
            "innerInstructions": [{
                "index": 2,
                "instructions": [{
                    "program": "spl-token-2022",
                    "parsed": {
                        "type": "transfer",
                        "info": {
                            "source": "InnerSource",
                            "destination": "InnerDestination",
                            "amount": "9007199254740993"
                        }
                    }
                }]
            }]
        }
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    adapters::append_solana_token_transfers(&mut lookup, &transaction, "devnet").unwrap();

    let values: Vec<_> = lookup
        .fields
        .iter()
        .map(|field| field.value.as_str())
        .collect();
    assert!(values.iter().all(|value| value.contains("network devnet")));
    assert!(values.iter().any(|value| {
        value.contains("spl-token transferChecked")
            && value.contains("instruction 0")
            && value.contains("TokenMint")
            && value.contains("raw amount 123456789")
            && value.contains("decimals 6")
    }));
    assert!(values.iter().any(|value| {
        value.contains("spl-token-2022 transfer")
            && value.contains("inner instruction 2:0")
            && value.contains("mint InnerMint")
            && value.contains("raw amount 9007199254740993")
            && value.contains("decimals 9")
            && value.contains("mint source transaction token balances")
            && value.contains("decimals source transaction token balances")
    }));
    assert!(
        lookup
            .notices
            .iter()
            .any(|notice| notice.contains("instruction-level evidence"))
    );
}

#[tokio::test]
async fn solana_transaction_lookup_uses_configured_cluster_for_token_transfers() {
    let signature = "1".repeat(64);
    let (provider, _, task) = start_mock(Mock {
        override_response: Some((
            StatusCode::OK,
            json!({"result": {
                "slot": 123,
                "meta": {
                    "err": null,
                    "fee": 5000,
                    "preTokenBalances": [],
                    "postTokenBalances": [],
                    "innerInstructions": []
                },
                "transaction": {
                    "signatures": [signature.clone()],
                    "message": {
                        "accountKeys": ["FeePayer"],
                        "instructions": [{
                            "program": "spl-token",
                            "parsed": {"type": "transferChecked", "info": {
                                "source": "SourceAccount",
                                "destination": "DestinationAccount",
                                "mint": "TokenMint",
                                "tokenAmount": {"amount": "123", "decimals": 0}
                            }}
                        }]
                    }
                }
            }}),
        )),
        ..Default::default()
    })
    .await;

    let result = adapters::lookup_with_cluster(
        Chain::Solana,
        "transaction",
        &signature,
        &provider,
        "devnet",
    )
    .await
    .unwrap();

    assert!(result.fields.iter().any(|field| {
        field.value.contains("network devnet")
            && field.value.contains("mint TokenMint")
            && field.value.contains("raw amount 123")
            && field.value.contains("decimals 0")
    }));
    task.abort();
}
#[test]
fn solana_parsed_token_transfers_disclose_unresolved_metadata() {
    let transaction = json!({
        "slot": 42,
        "transaction": {
            "signatures": ["signature"],
            "message": {
                "instructions": [{
                    "program": "spl-token",
                    "parsed": {"type": "transfer", "info": {
                        "source": "SourceAccount",
                        "destination": "DestinationAccount",
                        "amount": "123"
                    }}
                }]
            }
        },
        "meta": {"err": null}
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    adapters::append_solana_token_transfers(&mut lookup, &transaction, "mainnet-beta").unwrap();

    assert!(lookup.fields.iter().any(|field| {
        field.value.contains("mint unavailable")
            && field.value.contains("decimals unavailable")
            && field.value.contains("mint source unavailable")
    }));
    assert!(lookup.notices.iter().any(|notice| {
        notice.contains("incomplete mint or decimal metadata")
            && notice.contains("Missing values were not inferred")
    }));
}

#[test]
fn solana_parsed_token_transfers_skip_failed_transactions() {
    let transaction = json!({
        "transaction": {
            "message": {
                "instructions": [{
                    "program": "spl-token",
                    "parsed": {
                        "type": "transfer",
                        "info": {
                            "source": "SourceAccount",
                            "destination": "DestinationAccount",
                            "amount": "100"
                        }
                    }
                }]
            }
        },
        "meta": {"err": {"InstructionError": [0, "Custom"]}}
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    adapters::append_solana_token_transfers(&mut lookup, &transaction, "mainnet-beta").unwrap();

    assert!(lookup.fields.is_empty());
    assert!(
        lookup
            .notices
            .iter()
            .all(|notice| !notice.contains("instruction-level evidence"))
    );
}

#[test]
fn solana_parsed_token_transfers_reject_malformed_raw_amounts() {
    let transaction = json!({
        "slot": 42,
        "transaction": {
            "signatures": ["signature"],
            "message": {
                "instructions": [{
                    "program": "spl-token",
                    "parsed": {
                        "type": "transfer",
                        "info": {
                            "source": "SourceAccount",
                            "destination": "DestinationAccount",
                            "amount": 15
                        }
                    }
                }]
            }
        },
        "meta": {"err": null}
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    assert!(
        adapters::append_solana_token_transfers(&mut lookup, &transaction, "mainnet-beta").is_err()
    );

    let overflow = json!({
        "transaction": {"message": {"instructions": [{
            "program": "spl-token",
            "parsed": {"type": "transfer", "info": {
                "source": "SourceAccount",
                "destination": "DestinationAccount",
                "amount": "18446744073709551616"
            }}
        }]}},
        "meta": {"err": null}
    });
    assert!(
        adapters::append_solana_token_transfers(&mut lookup, &overflow, "mainnet-beta").is_err()
    );
}

#[tokio::test]
async fn solana_lookup_exposes_requested_finalized_commitment_separately_from_execution_status() {
    let (provider, state, task) = start_mock(Mock {
        override_response: Some((
            StatusCode::OK,
            json!({"result": {
                "slot": 123,
                "meta": {"err": null, "fee": 5000},
                "transaction": {"message": {"accountKeys": ["FeePayer"]}}
            }}),
        )),
        ..Default::default()
    })
    .await;

    let result = adapters::lookup_with_cluster(
        Chain::Solana,
        "transaction",
        &"1".repeat(64),
        &provider,
        "mainnet-beta",
    )
    .await
    .unwrap();

    assert!(
        result
            .fields
            .iter()
            .any(|field| field.label == "Status" && field.value == "Success")
    );
    assert!(
        result
            .fields
            .iter()
            .any(|field| field.label == "Requested commitment" && field.value == "finalized")
    );
    assert!(
        result
            .notices
            .iter()
            .any(|notice| notice.contains("not an independent verification of fork canonicality"))
    );
    assert!(state.calls.lock().unwrap().iter().any(|(_, body)| {
        body["method"] == "getTransaction" && body["params"][1]["commitment"] == "finalized"
    }));

    task.abort();
}

#[test]
fn solana_signature_pages_validate_records_and_return_next_cursor_only_for_full_pages() {
    let signature = "1".repeat(64);
    let full_page = Value::Array(
        (0..1000)
            .map(|slot| {
                json!({
                    "signature": signature,
                    "slot": slot,
                    "err": null
                })
            })
            .collect(),
    );

    let page = adapters::parse_solana_signature_page(&full_page).unwrap();
    assert_eq!(page.transactions.len(), 1000);
    assert_eq!(page.next_cursor.as_deref(), Some(signature.as_str()));
    assert!(page.has_more);

    let short_page = json!([{
        "signature": signature,
        "slot": 42,
        "err": {"InstructionError": [0, "Custom"]}
    }]);
    let page = adapters::parse_solana_signature_page(&short_page).unwrap();
    assert_eq!(page.transactions.len(), 1);
    assert_eq!(page.transactions[0].status, "Failed");
    assert_eq!(page.transactions[0].position, "42");
    assert_eq!(page.next_cursor, None);
    assert!(!page.has_more);

    assert!(
        adapters::parse_solana_signature_page(&json!([{
            "signature": "not-a-signature",
            "slot": 42,
            "err": null
        }]))
        .is_err()
    );
    assert!(
        adapters::parse_solana_signature_page(&json!([{
            "signature": signature,
            "slot": "42",
            "err": null
        }]))
        .is_err()
    );
}

#[tokio::test]
async fn solana_signature_page_sends_cursor_and_bounds_requests() {
    let cursor = "1".repeat(64);
    let address = "11111111111111111111111111111111";
    let (provider, state, task) = start_mock(Mock::default()).await;

    let page = adapters::get_solana_signature_page(&provider, address, Some(&cursor), 25)
        .await
        .unwrap();
    assert_eq!(page.transactions.len(), 1);
    assert!(!page.has_more);

    let request_params = {
        let calls = state.calls.lock().unwrap();
        let (_, body) = calls
            .iter()
            .find(|(_, body)| body["method"] == "getSignaturesForAddress")
            .unwrap();
        body["params"].clone()
    };
    assert_eq!(request_params[0], address);
    assert_eq!(request_params[1]["before"], cursor);
    assert_eq!(request_params[1]["limit"], 25);
    assert_eq!(request_params[1]["commitment"], "finalized");

    assert!(
        adapters::get_solana_signature_page(&provider, address, None, 0)
            .await
            .is_err()
    );
    assert!(
        adapters::get_solana_signature_page(&provider, address, None, 1001)
            .await
            .is_err()
    );
    assert!(
        adapters::get_solana_signature_page(&provider, address, Some("invalid"), 20)
            .await
            .is_err()
    );

    task.abort();
}

#[tokio::test]
async fn solana_address_lookup_exposes_requested_finalized_commitment() {
    let (provider, state, task) = start_mock(Mock {
        override_response: Some((StatusCode::OK, json!({"result": {"value": 1234567890}}))),
        ..Default::default()
    })
    .await;

    let result = adapters::lookup_with_cluster(
        Chain::Solana,
        "address",
        "11111111111111111111111111111111",
        &provider,
        "mainnet-beta",
    )
    .await
    .unwrap();

    assert!(
        result
            .fields
            .iter()
            .any(|field| { field.label == "Requested commitment" && field.value == "finalized" })
    );
    assert!(
        result
            .notices
            .iter()
            .any(|notice| { notice.contains("fork canonicality is not independently verified") })
    );
    assert!(state.calls.lock().unwrap().iter().any(|(_, body)| {
        body["method"] == "getBalance" && body["params"][1]["commitment"] == "finalized"
    }));

    task.abort();
}

#[tokio::test]
async fn solana_missing_execution_metadata_is_not_reported_as_success() {
    for (meta, expected, warns) in [
        (Value::Null, "Execution status unavailable", true),
        (json!({}), "Execution status unavailable", true),
        (json!({"fee": 5000}), "Execution status unavailable", true),
        (json!({"err": null, "fee": 5000}), "Success", false),
        (
            json!({"err": {"InstructionError": [0, "Custom"]}}),
            "Failed",
            false,
        ),
    ] {
        let (provider, _, task) = start_mock(Mock {
            override_response: Some((
                StatusCode::OK,
                json!({"result": {"slot": 123, "meta": meta}}),
            )),
            ..Default::default()
        })
        .await;
        let result = adapters::lookup_with_cluster(
            Chain::Solana,
            "transaction",
            &"1".repeat(64),
            &provider,
            "mainnet-beta",
        )
        .await
        .unwrap();
        assert!(
            result
                .fields
                .iter()
                .any(|field| { field.label == "Status" && field.value == expected })
        );
        assert_eq!(
            result
                .notices
                .iter()
                .any(|notice| notice.contains("execution error status is missing")),
            warns
        );
        task.abort();
    }
}

#[tokio::test]
async fn solana_transaction_reports_fee_payer_from_first_account_key() {
    for (account_key, expected) in [
        (json!("FeePayer111"), "FeePayer111"),
        (
            json!({"pubkey":"FeePayer222","signer":true,"writable":true}),
            "FeePayer222",
        ),
    ] {
        let (provider, _, task) = start_mock(Mock {
            override_response: Some((
                StatusCode::OK,
                json!({"result":{
                    "slot":123,
                    "meta":{"err":null,"fee":5000},
                    "transaction":{"message":{"accountKeys":[account_key]}}
                }}),
            )),
            ..Default::default()
        })
        .await;
        let result = adapters::lookup_with_cluster(
            Chain::Solana,
            "transaction",
            &"1".repeat(64),
            &provider,
            "mainnet-beta",
        )
        .await
        .unwrap();
        assert!(
            result
                .fields
                .iter()
                .any(|field| field.label == "Fee payer" && field.value == expected)
        );
        task.abort();
    }
}

#[test]
fn solana_account_lifecycle_classifies_creation_and_token_account_closure() {
    let transaction = json!({
        "meta": {
            "err": null,
            "innerInstructions": [{
                "index": 0,
                "instructions": [{
                    "program": "spl-token-2022",
                    "parsed": {"type": "closeAccount", "info": {
                        "account": "TokenAccount",
                        "destination": "RefundWallet",
                        "owner": "Wallet"
                    }}
                }]
            }]
        },
        "transaction": {"message": {"instructions": [{
            "program": "system",
            "parsed": {"type": "createAccount", "info": {
                "source": "Payer",
                "newAccount": "NewAccount",
                "lamports": 2039280,
                "space": 165,
                "owner": "TokenProgram"
            }}
        }]}}
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    adapters::append_solana_account_lifecycle(&mut lookup, &transaction).unwrap();

    assert!(lookup.fields.iter().any(|field| {
        field.label == "Executed SOL account creation funding"
            && field.value.contains("NewAccount")
            && field.value.contains("0.00203928 SOL")
    }));
    assert!(lookup.fields.iter().any(|field| {
        field.label == "Executed token account closure"
            && field.value.contains("TokenAccount")
            && field.value.contains("RefundWallet")
            && field
                .value
                .contains("reclaimed amount unavailable from balance metadata")
    }));
}

#[test]
fn solana_account_lifecycle_skips_failed_transactions() {
    let transaction = json!({
        "meta": {"err": {"InstructionError": [0, "Custom"]}},
        "transaction": {"message": {"instructions": [{
            "program": "system",
            "parsed": {"type": "createAccount", "info": {
                "source": "Payer", "newAccount": "NewAccount", "lamports": 1000
            }}
        }]}}
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    adapters::append_solana_account_lifecycle(&mut lookup, &transaction).unwrap();

    assert!(lookup.fields.is_empty());
    assert_eq!(lookup.notices, vec![Chain::Solana.notice().to_owned()]);
}

#[tokio::test]
async fn finalized_blockhash_uses_finalized_get_block_and_safe_provider_identity() {
    let (provider, state, task) = mock(false).await;

    let blockhash = finalized_blockhash(&provider, 123).await;

    assert_eq!(blockhash.as_deref(), Some("finalized-block-hash"));
    assert!(state.calls.lock().unwrap().iter().any(|(_, body)| {
        body["method"] == "getBlock"
            && body["params"][0] == 123
            && body["params"][1]["commitment"] == "finalized"
            && body["params"][1]["transactionDetails"] == "none"
    }));
    assert_eq!(
        Provider::new(
            Some("https://rpc.example.test/path?api-key=do-not-store".into()),
            None
        )
        .source(),
        "rpc.example.test"
    );

    task.abort();
}

#[test]
fn solana_finality_observation_is_exposed_in_lookup_json() {
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));
    lookup.solana_observation = Some(SolanaObservationSummary {
        cluster: "devnet".into(),
        signature: "signature".into(),
        slot: 42,
        blockhash: "blockhash".into(),
        provider: "rpc.example.test".into(),
        commitment: "finalized".into(),
        status: "canonical".into(),
        revision: 2,
    });

    let response = serde_json::to_value(lookup).unwrap();
    assert_eq!(response["solana_observation"]["cluster"], "devnet");
    assert_eq!(response["solana_observation"]["commitment"], "finalized");
    assert_eq!(response["solana_observation"]["status"], "canonical");
    assert_eq!(response["solana_observation"]["revision"], 2);
}

#[test]
fn solana_account_closure_reports_exact_reclaimed_lamports_from_balance_evidence() {
    let transaction = json!({
        "meta": {
            "err": null,
            "preBalances": [1000000, 2039280, 0],
            "postBalances": [995000, 0, 2039280]
        },
        "transaction": {
            "message": {
                "accountKeys": ["FeePayer", "TokenAccount", "RefundWallet"],
                "instructions": [{
                    "program": "spl-token",
                    "parsed": {"type": "closeAccount", "info": {
                        "account": "TokenAccount",
                        "destination": "RefundWallet",
                        "owner": "Wallet"
                    }}
                }]
            }
        }
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    adapters::append_solana_account_lifecycle(&mut lookup, &transaction).unwrap();

    assert!(lookup.fields.iter().any(|field| {
        field.label == "Executed token account closure"
            && field.value.contains("refund destination RefundWallet")
            && field.value.contains("0.00203928 SOL")
            && field.value.contains("2039280 lamports")
    }));
}

#[test]
fn solana_account_closure_does_not_infer_refund_without_balance_evidence() {
    let transaction = json!({
        "meta": {"err": null},
        "transaction": {
            "message": {
                "accountKeys": ["FeePayer", "TokenAccount", "RefundWallet"],
                "instructions": [{
                    "program": "spl-token",
                    "parsed": {"type": "closeAccount", "info": {
                        "account": "TokenAccount",
                        "destination": "RefundWallet"
                    }}
                }]
            }
        }
    });
    let mut lookup = Lookup::new(Chain::Solana, "transaction", "signature", json!({}));

    adapters::append_solana_account_lifecycle(&mut lookup, &transaction).unwrap();

    assert!(lookup.fields.iter().any(|field| {
        field.label == "Executed token account closure"
            && field.value.contains("reclaimed amount unavailable")
    }));
}

#[tokio::test]
async fn solana_transaction_reports_fee_separately_from_transfer_evidence() {
    let (provider, _, task) = start_mock(Mock {
        override_response: Some((
            StatusCode::OK,
            json!({"result": {
                "slot": 123,
                "meta": {
                    "err": null,
                    "fee": 5000,
                    "preBalances": [100000],
                    "postBalances": [95000],
                    "innerInstructions": [],
                    "preTokenBalances": [],
                    "postTokenBalances": []
                },
                "transaction": {
                    "signatures": ["1111111111111111111111111111111111111111111111111111111111111111"],
                    "message": {
                        "accountKeys": ["FeePayer"],
                        "instructions": []
                    }
                }
            }}),
        )),
        ..Default::default()
    })
    .await;

    let result = adapters::lookup_with_cluster(
        Chain::Solana,
        "transaction",
        &"1".repeat(64),
        &provider,
        "mainnet-beta",
    )
    .await
    .unwrap();

    assert!(result.fields.iter().any(|field| {
        field.label == "Transaction fee" && field.value == "0.000005 SOL (5000 lamports)"
    }));
    assert!(
        result
            .fields
            .iter()
            .any(|field| field.label == "Fee payer" && field.value == "FeePayer")
    );
    assert!(
        result
            .fields
            .iter()
            .all(|field| field.label != "Executed native SOL transfer")
    );
    assert!(
        result
            .notices
            .iter()
            .any(|notice| notice.contains("separate from transfer instructions"))
    );

    task.abort();
}
