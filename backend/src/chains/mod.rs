mod adapters;
mod provider;
#[cfg(test)]
mod tests;

use crate::api::error::ApiError;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use provider::Provider;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;

type Result<T> = std::result::Result<T, ApiError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chain {
    Solana,
    Bitcoin,
    Zcash,
    Monero,
}
impl Chain {
    const ALL: [Self; 4] = [Self::Solana, Self::Bitcoin, Self::Zcash, Self::Monero];
    fn slug(self) -> &'static str {
        match self {
            Self::Solana => "solana",
            Self::Bitcoin => "bitcoin",
            Self::Zcash => "zcash",
            Self::Monero => "monero",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Solana => "Solana",
            Self::Bitcoin => "Bitcoin",
            Self::Zcash => "Zcash",
            Self::Monero => "Monero",
        }
    }
    fn env(self) -> &'static str {
        match self {
            Self::Solana => "SOLANA_RPC_URL",
            Self::Bitcoin => "BITCOIN_API_URL",
            Self::Zcash => "ZCASH_RPC_URL",
            Self::Monero => "MONERO_RPC_URL",
        }
    }
    fn default_url(self) -> Option<&'static str> {
        match self {
            Self::Solana => Some("https://api.mainnet-beta.solana.com"),
            Self::Bitcoin => Some("https://blockstream.info/api"),
            Self::Zcash => None,
            Self::Monero => Some("https://xmr-node.cakewallet.com:18081"),
        }
    }
    fn parse(s: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.slug() == s)
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "Unknown chain.".into()))
    }
    fn notice(self) -> &'static str {
        match self {
            Self::Solana => {
                "Native SOL balance and up to 20 recent signatures. Token balances and complete history are not included."
            }
            Self::Bitcoin => {
                "Confirmed balance, unconfirmed balance change and the provider's first page of address transactions via an Esplora API."
            }
            Self::Zcash => {
                "Public transaction data and address validation only. Shielded senders, recipients, amounts and balances are not publicly visible. Historical transactions require a node with txindex enabled."
            }
            Self::Monero => {
                "Public transaction metadata only. A daemon cannot reveal an address balance, history, real sender, recipient or RingCT amounts. View keys are not requested or stored."
            }
        }
    }
}

#[derive(Clone)]
pub struct Connections {
    providers: Vec<(Chain, Provider)>,
    pool: Option<PgPool>,
    solana_cluster: String,
}
impl Connections {
    pub fn from_env() -> Self {
        Self {
            providers: Chain::ALL
                .into_iter()
                .map(|chain| (chain, Provider::from_env(chain)))
                .collect(),
            pool: None,
            solana_cluster: std::env::var("SOLANA_CLUSTER")
                .unwrap_or_else(|_| "mainnet-beta".into()),
        }
    }
    pub fn with_pool(mut self, pool: PgPool) -> Self {
        self.pool = Some(pool);
        self
    }

    pub async fn run_metadata_gap_worker(self) {
        let Some(pool) = self.pool.clone() else {
            return;
        };
        let provider = self.provider(Chain::Solana).clone();
        let cluster = self.solana_cluster;
        if provider.url.is_none() {
            eprintln!("Solana metadata retry worker is disabled: no provider configured.");
            return;
        }
        let provider_name = provider.source();
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));

        loop {
            interval.tick().await;
            let gaps = match crate::indexer::solana_metadata_gaps::claim_due(
                &pool,
                &cluster,
                &provider_name,
                10,
            )
            .await
            {
                Ok(gaps) => gaps,
                Err(error) => {
                    eprintln!("Unable to claim Solana metadata gaps: {error}");
                    continue;
                }
            };

            for gap in gaps {
                match adapters::solana_transaction(&gap.signature, &provider).await {
                    Ok(transaction) => {
                        let transaction_signature = transaction
                            .pointer("/transaction/signatures/0")
                            .and_then(Value::as_str);
                        let slot = transaction
                            .get("slot")
                            .and_then(Value::as_u64)
                            .and_then(|value| i64::try_from(value).ok());
                        if transaction_signature != Some(gap.signature.as_str()) || slot.is_none() {
                            if let Err(error) =
                                crate::indexer::solana_metadata_gaps::record_retry_failure(
                                    &pool,
                                    &gap.cluster,
                                    &gap.signature,
                                    &provider_name,
                                    StatusCode::BAD_GATEWAY,
                                    true,
                                )
                                .await
                            {
                                eprintln!(
                                    "Unable to record malformed recovered Solana transaction {}: {error}",
                                    gap.signature
                                );
                            }
                            continue;
                        }

                        let recovered_metadata = match serde_json::to_string(&transaction) {
                            Ok(metadata) => metadata,
                            Err(error) => {
                                eprintln!(
                                    "Unable to serialize recovered Solana transaction {}: {error}",
                                    gap.signature
                                );
                                continue;
                            }
                        };

                        let recovered = match crate::indexer::solana_movements::parse_movements(
                            &transaction,
                            &gap.cluster,
                        ) {
                            Ok(movements) => movements,
                            Err(error) => {
                                eprintln!(
                                    "Unable to decode recovered Solana transaction {}: {error}",
                                    gap.signature
                                );
                                if let Err(persist_error) =
                                    crate::indexer::solana_metadata_gaps::record_retry_failure(
                                        &pool,
                                        &gap.cluster,
                                        &gap.signature,
                                        &provider_name,
                                        StatusCode::BAD_GATEWAY,
                                        true,
                                    )
                                    .await
                                {
                                    eprintln!(
                                        "Unable to record malformed recovered movement data {}: {persist_error}",
                                        gap.signature
                                    );
                                }
                                continue;
                            }
                        };

                        let addresses = match crate::indexer::solana_movement_store::indexed_addresses_for_signature(
                            &pool,
                            &gap.cluster,
                            &gap.signature,
                            100,
                        )
                        .await
                        {
                            Ok(addresses) => addresses,
                            Err(error) => {
                                eprintln!(
                                    "Unable to find indexed addresses for recovered signature {}: {error}",
                                    gap.signature
                                );
                                continue;
                            }
                        };

                        if addresses.is_empty() {
                            if let Err(error) =
                                crate::indexer::solana_metadata_gaps::resolve_with_metadata(
                                    &pool,
                                    &gap.cluster,
                                    &gap.signature,
                                    &recovered_metadata,
                                )
                                .await
                            {
                                eprintln!(
                                    "Unable to persist recovered Solana metadata for {}: {error}",
                                    gap.signature
                                );
                            }
                            continue;
                        }

                        let mut persistence_failed = false;
                        for address in addresses {
                            let address_movements = recovered
                                .iter()
                                .filter(|movement| {
                                    movement.source == address || movement.destination == address
                                })
                                .cloned()
                                .collect::<Vec<_>>();
                            if let Err(error) =
                                crate::indexer::solana_movement_store::persist_decoded(
                                    &pool,
                                    &gap.cluster,
                                    &address,
                                    &gap.signature,
                                    &provider_name,
                                    &address_movements,
                                )
                                .await
                            {
                                persistence_failed = true;
                                eprintln!(
                                    "Unable to persist recovered movements for {} at {}: {error}",
                                    gap.signature, address
                                );
                            }
                        }

                        if persistence_failed {
                            continue;
                        }

                        let remaining_addresses =
                            crate::indexer::solana_movement_store::indexed_addresses_for_signature(
                                &pool,
                                &gap.cluster,
                                &gap.signature,
                                1,
                            )
                            .await;
                        match remaining_addresses {
                            Ok(addresses) if !addresses.is_empty() => continue,
                            Ok(_) => {}
                            Err(error) => {
                                eprintln!(
                                    "Unable to verify remaining indexed addresses for recovered signature {}: {error}",
                                    gap.signature
                                );
                                continue;
                            }
                        }

                        if let Err(error) =
                            crate::indexer::solana_metadata_gaps::resolve_with_metadata(
                                &pool,
                                &gap.cluster,
                                &gap.signature,
                                &recovered_metadata,
                            )
                            .await
                        {
                            eprintln!(
                                "Unable to persist recovered Solana metadata for {}: {error}",
                                gap.signature
                            );
                        }
                    }
                    Err(error) => {
                        if let Err(persist_error) =
                            crate::indexer::solana_metadata_gaps::record_retry_failure(
                                &pool,
                                &gap.cluster,
                                &gap.signature,
                                &provider_name,
                                error.0,
                                error.1 == MALFORMED_PROVIDER_MESSAGE,
                            )
                            .await
                        {
                            eprintln!(
                                "Unable to update Solana metadata gap {} after attempt {}: {persist_error}",
                                gap.signature, gap.attempts
                            );
                        }
                    }
                }
            }
        }
    }

    fn provider(&self, chain: Chain) -> &Provider {
        &self
            .providers
            .iter()
            .find(|(c, _)| *c == chain)
            .expect("all chains configured")
            .1
    }
}

#[derive(Serialize)]
struct ChainInfo {
    chain: &'static str,
    name: &'static str,
    configured: bool,
    notice: &'static str,
}
#[derive(Serialize)]
pub struct Field {
    label: String,
    value: String,
}
#[derive(Serialize)]
pub struct RelatedTransaction {
    hash: String,
    status: String,
    position: String,
}
#[derive(Debug, Serialize)]
pub struct SolanaObservationSummary {
    cluster: String,
    signature: String,
    slot: i64,
    blockhash: String,
    provider: String,
    commitment: String,
    status: String,
    revision: i64,
}

#[derive(Serialize)]
pub struct Lookup {
    chain: &'static str,
    kind: String,
    target: String,
    fields: Vec<Field>,
    transactions: Vec<RelatedTransaction>,
    notices: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    solana_observation: Option<SolanaObservationSummary>,
    // Keep raw integer amounts exact across the JavaScript JSON boundary.
    public_data: String,
}
impl Lookup {
    fn new(chain: Chain, kind: &str, target: &str, data: Value) -> Self {
        Self {
            chain: chain.slug(),
            kind: kind.into(),
            target: target.into(),
            fields: vec![],
            transactions: vec![],
            notices: vec![chain.notice().into()],
            solana_observation: None,
            public_data: serde_json::to_string_pretty(&data).unwrap_or_default(),
        }
    }
    fn field(&mut self, label: &str, value: impl ToString) {
        self.fields.push(Field {
            label: label.into(),
            value: value.to_string(),
        });
    }
}

pub fn router(connections: Connections) -> Router {
    Router::new()
        .route("/api/v1/chains", get(list))
        .route("/api/v1/chains/{chain}/status", get(status))
        .route("/api/v1/chains/{chain}/coverage", get(coverage))
        .route(
            "/api/v1/chains/solana/addresses/{address}/history",
            get(get_solana_address_history),
        )
        .route(
            "/api/v1/chains/solana/addresses/{address}/history/index",
            post(index_solana_address_history),
        )
        .route(
            "/api/v1/chains/solana/addresses/{address}/movements",
            get(get_solana_address_movements),
        )
        .route(
            "/api/v1/chains/solana/addresses/{address}/movements/decode",
            post(decode_solana_address_movements),
        )
        .route(
            "/api/v1/chains/solana/addresses/{address}/trace",
            post(trace_solana_address),
        )
        .route(
            "/api/v1/chains/{chain}/metadata-gaps/{signature}",
            get(metadata_gap),
        )
        .route("/api/v1/chains/{chain}/{kind}/{target}", get(lookup))
        .with_state(connections)
}
async fn list(State(state): State<Connections>) -> Json<Vec<ChainInfo>> {
    Json(
        Chain::ALL
            .into_iter()
            .map(|chain| ChainInfo {
                chain: chain.slug(),
                name: chain.name(),
                configured: state.provider(chain).url.is_some(),
                notice: chain.notice(),
            })
            .collect(),
    )
}
async fn status(
    State(state): State<Connections>,
    Path(chain): Path<String>,
) -> Result<Json<Value>> {
    let chain = Chain::parse(&chain)?;
    let position = adapters::status(chain, state.provider(chain)).await?;
    Ok(Json(
        serde_json::json!({ "chain": chain.slug(), "status": "connected", "position": position }),
    ))
}
async fn coverage(
    State(state): State<Connections>,
    Path(chain): Path<String>,
) -> Result<Json<crate::indexer::solana_coverage::SolanaCoverageReport>> {
    let chain = Chain::parse(&chain)?;
    if chain != Chain::Solana {
        return Err(ApiError(
            StatusCode::NOT_IMPLEMENTED,
            "Coverage reporting is currently available for Solana only.".into(),
        ));
    }
    let pool = state.pool.as_ref().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Coverage persistence is unavailable.".into(),
        )
    })?;
    let provider = state.provider(chain);
    let report = crate::indexer::solana_coverage::report(
        pool,
        &state.solana_cluster,
        &provider.source(),
        provider.url.is_some(),
    )
    .await
    .map_err(|_| bad_provider())?;
    Ok(Json(report))
}

#[derive(Debug, Deserialize)]
struct SolanaAddressHistoryQuery {
    limit: Option<u64>,
}

#[derive(Debug, Serialize)]
struct SolanaAddressHistoryResponse {
    chain: &'static str,
    cluster: String,
    address: String,
    total_signatures_indexed: i64,
    has_more: bool,
    checkpoint: Option<crate::indexer::solana_address_history::AddressHistoryCheckpoint>,
    signatures: Vec<crate::indexer::solana_address_history::IndexedSignature>,
}

async fn get_solana_address_history(
    State(state): State<Connections>,
    Path(address): Path<String>,
    Query(query): Query<SolanaAddressHistoryQuery>,
) -> Result<Json<SolanaAddressHistoryResponse>> {
    if !valid_target(Chain::Solana, "address", &address) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid Solana address.".into(),
        ));
    }
    let limit = query.limit.unwrap_or(100);
    if !(1..=500).contains(&limit) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "History result limit must be between 1 and 500.".into(),
        ));
    }
    let pool = state.pool.as_ref().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Address-history persistence is unavailable.".into(),
        )
    })?;
    let checkpoint =
        crate::indexer::solana_address_history::checkpoint(pool, &state.solana_cluster, &address)
            .await
            .map_err(|_| bad_provider())?;
    let signatures = crate::indexer::solana_address_history::recent_signatures(
        pool,
        &state.solana_cluster,
        &address,
        limit,
    )
    .await
    .map_err(|_| bad_provider())?;
    let total_signatures_indexed = checkpoint
        .as_ref()
        .map(|value| value.signatures_indexed)
        .unwrap_or(0);

    Ok(Json(SolanaAddressHistoryResponse {
        chain: "solana",
        cluster: state.solana_cluster.clone(),
        address,
        total_signatures_indexed,
        has_more: total_signatures_indexed > signatures.len() as i64,
        checkpoint,
        signatures,
    }))
}

#[derive(Debug, Deserialize)]
struct IndexSolanaAddressHistoryRequest {
    limit: Option<u64>,
}

#[derive(Debug, Serialize)]
struct IndexSolanaAddressHistoryResponse {
    chain: &'static str,
    cluster: String,
    address: String,
    provider: String,
    page_size: u64,
    indexed_page: bool,
    page_signatures: usize,
    checkpoint: crate::indexer::solana_address_history::AddressHistoryCheckpoint,
    has_more: bool,
    next_cursor: Option<String>,
}

async fn index_solana_address_history(
    State(state): State<Connections>,
    Path(address): Path<String>,
    Json(request): Json<IndexSolanaAddressHistoryRequest>,
) -> Result<Json<IndexSolanaAddressHistoryResponse>> {
    if !valid_target(Chain::Solana, "address", &address) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid Solana address.".into(),
        ));
    }
    let limit = request.limit.unwrap_or(100);
    if !(1..=1000).contains(&limit) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "History page size must be between 1 and 1000.".into(),
        ));
    }
    crate::indexer::solana_coverage::validate_cluster(&state.solana_cluster).map_err(|_| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Unsupported Solana cluster configuration.".into(),
        )
    })?;
    let pool = state.pool.as_ref().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Address-history persistence is unavailable.".into(),
        )
    })?;
    let provider = state.provider(Chain::Solana);
    let provider_name = provider.source();
    let existing =
        crate::indexer::solana_address_history::checkpoint(pool, &state.solana_cluster, &address)
            .await
            .map_err(|_| {
                ApiError(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Unable to read the address-history checkpoint.".into(),
                )
            })?;

    if let Some(checkpoint) = existing.as_ref()
        && checkpoint.exhausted
    {
        return Ok(Json(IndexSolanaAddressHistoryResponse {
            chain: "solana",
            cluster: state.solana_cluster.clone(),
            address,
            provider: provider_name,
            page_size: limit,
            indexed_page: false,
            page_signatures: 0,
            has_more: false,
            next_cursor: None,
            checkpoint: checkpoint.clone(),
        }));
    }

    let expected_before = existing
        .as_ref()
        .and_then(|checkpoint| checkpoint.next_before.as_deref());
    let page =
        adapters::get_solana_signature_page(provider, &address, expected_before, limit).await?;
    let mut signatures = Vec::with_capacity(page.transactions.len());
    for transaction in &page.transactions {
        let slot = transaction
            .position
            .parse::<u64>()
            .ok()
            .and_then(|slot| i64::try_from(slot).ok())
            .ok_or_else(malformed_provider)?;
        signatures.push(crate::indexer::solana_address_history::SignatureRecord {
            signature: transaction.hash.clone(),
            slot,
            succeeded: transaction.status == "Success",
        });
    }
    let page_signatures = signatures.len();
    let exhausted = !page.has_more;
    let next_cursor = page.next_cursor.clone();
    let checkpoint = crate::indexer::solana_address_history::persist_page(
        pool,
        crate::indexer::solana_address_history::AddressHistoryPage {
            cluster: &state.solana_cluster,
            address: &address,
            provider: &provider_name,
            expected_before,
            next_before: next_cursor.as_deref(),
            exhausted,
            signatures: &signatures,
        },
    )
    .await
    .map_err(|_| {
        ApiError(
            StatusCode::CONFLICT,
            "The address-history checkpoint changed or the page could not be persisted. Retry the request.".into(),
        )
    })?;

    Ok(Json(IndexSolanaAddressHistoryResponse {
        chain: "solana",
        cluster: state.solana_cluster.clone(),
        address,
        provider: provider_name,
        page_size: limit,
        indexed_page: true,
        page_signatures,
        has_more: !checkpoint.exhausted,
        next_cursor: checkpoint.next_before.clone(),
        checkpoint,
    }))
}

#[derive(Debug, Deserialize)]
struct SolanaMovementsQuery {
    limit: Option<u64>,
}

#[derive(Debug, Serialize)]
struct SolanaAddressMovementsResponse {
    chain: &'static str,
    cluster: String,
    address: String,
    limit: u64,
    movements: Vec<crate::indexer::solana_movement_store::IndexedSolanaMovement>,
    coverage_notice: &'static str,
}

async fn get_solana_address_movements(
    State(state): State<Connections>,
    Path(address): Path<String>,
    Query(query): Query<SolanaMovementsQuery>,
) -> Result<Json<SolanaAddressMovementsResponse>> {
    if !valid_target(Chain::Solana, "address", &address) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid Solana address.".into(),
        ));
    }
    let limit = query.limit.unwrap_or(100);
    if !(1..=500).contains(&limit) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Movement result limit must be between 1 and 500.".into(),
        ));
    }
    let pool = state.pool.as_ref().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Solana movement persistence is unavailable.".into(),
        )
    })?;
    let movements = crate::indexer::solana_movement_store::recent_movements(
        pool,
        &state.solana_cluster,
        &address,
        limit,
    )
    .await
    .map_err(|_| bad_provider())?;

    Ok(Json(SolanaAddressMovementsResponse {
        chain: "solana",
        cluster: state.solana_cluster.clone(),
        address,
        limit,
        movements,
        coverage_notice: "Only decoded movements involving this address are returned. Decode coverage is limited to signatures already indexed in address history; this is not a claim of complete wallet history.",
    }))
}

#[derive(Debug, Deserialize)]
struct DecodeSolanaAddressMovementsRequest {
    limit: Option<u64>,
}

#[derive(Debug, Serialize)]
struct DecodeSolanaAddressMovementsResponse {
    chain: &'static str,
    cluster: String,
    address: String,
    provider: String,
    checked_signatures: usize,
    newly_decoded_signatures: usize,
    persisted_movements: usize,
    failed_signatures: usize,
    deferred_signatures: i64,
    has_pending_signatures: bool,
    coverage_notice: String,
}

async fn decode_solana_address_movements(
    State(state): State<Connections>,
    Path(address): Path<String>,
    Json(request): Json<DecodeSolanaAddressMovementsRequest>,
) -> Result<Json<DecodeSolanaAddressMovementsResponse>> {
    if !valid_target(Chain::Solana, "address", &address) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid Solana address.".into(),
        ));
    }
    let limit = request.limit.unwrap_or(25);
    if !(1..=100).contains(&limit) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Movement decode batch size must be between 1 and 100.".into(),
        ));
    }
    crate::indexer::solana_coverage::validate_cluster(&state.solana_cluster).map_err(|_| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Unsupported Solana cluster configuration.".into(),
        )
    })?;
    let pool = state.pool.as_ref().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Solana movement persistence is unavailable.".into(),
        )
    })?;
    let provider = state.provider(Chain::Solana);
    let provider_name = provider.source();
    let pending = crate::indexer::solana_movement_store::pending_decodes(
        pool,
        &state.solana_cluster,
        &address,
        limit,
    )
    .await
    .map_err(|_| bad_provider())?;

    let checked_signatures = pending.len();
    let mut newly_decoded_signatures = 0;
    let mut persisted_movements = 0;
    let mut failed_signatures = 0;

    for signature in pending {
        let movements = if signature.succeeded {
            let transaction =
                match adapters::solana_transaction(&signature.signature, provider).await {
                    Ok(transaction) => transaction,
                    Err(error) => {
                        crate::indexer::solana_metadata_gaps::record(
                            pool,
                            &state.solana_cluster,
                            &signature.signature,
                            &provider_name,
                            error.0,
                            error.1 == MALFORMED_PROVIDER_MESSAGE,
                        )
                        .await
                        .map_err(|_| {
                            ApiError(
                                StatusCode::SERVICE_UNAVAILABLE,
                                "Unable to persist the Solana transaction metadata gap.".into(),
                            )
                        })?;
                        failed_signatures += 1;
                        continue;
                    }
                };

            let transaction_signature = transaction
                .pointer("/transaction/signatures/0")
                .and_then(Value::as_str);
            let slot = transaction.get("slot").and_then(Value::as_u64);
            if transaction_signature != Some(signature.signature.as_str())
                || slot.and_then(|value| i64::try_from(value).ok()) != Some(signature.slot)
            {
                crate::indexer::solana_metadata_gaps::record(
                    pool,
                    &state.solana_cluster,
                    &signature.signature,
                    &provider_name,
                    StatusCode::BAD_GATEWAY,
                    true,
                )
                .await
                .map_err(|_| {
                    ApiError(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "Unable to persist the malformed Solana transaction gap.".into(),
                    )
                })?;
                failed_signatures += 1;
                continue;
            }

            match crate::indexer::solana_movements::parse_movements(
                &transaction,
                &state.solana_cluster,
            ) {
                Ok(movements) => movements
                    .into_iter()
                    .filter(|movement| {
                        movement.source == address || movement.destination == address
                    })
                    .collect::<Vec<_>>(),
                Err(_) => {
                    crate::indexer::solana_metadata_gaps::record(
                        pool,
                        &state.solana_cluster,
                        &signature.signature,
                        &provider_name,
                        StatusCode::BAD_GATEWAY,
                        true,
                    )
                    .await
                    .map_err(|_| {
                        ApiError(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "Unable to persist the malformed Solana movement gap.".into(),
                        )
                    })?;
                    failed_signatures += 1;
                    continue;
                }
            }
        } else {
            // Failed transactions have no executed movement evidence, but are marked decoded
            // so every subsequent request does not retry the same signature.
            Vec::new()
        };

        let movement_count = movements.len();
        let inserted = crate::indexer::solana_movement_store::persist_decoded(
            pool,
            &state.solana_cluster,
            &address,
            &signature.signature,
            &provider_name,
            &movements,
        )
        .await
        .map_err(|_| bad_provider())?;
        if inserted {
            newly_decoded_signatures += 1;
            persisted_movements += movement_count;
        }
        crate::indexer::solana_metadata_gaps::resolve(
            pool,
            &state.solana_cluster,
            &signature.signature,
        )
        .await
        .map_err(|_| {
            ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "Unable to resolve the Solana transaction metadata gap.".into(),
            )
        })?;
    }

    let remaining = crate::indexer::solana_movement_store::pending_decodes(
        pool,
        &state.solana_cluster,
        &address,
        1,
    )
    .await
    .map_err(|_| bad_provider())?;
    let deferred_signatures = crate::indexer::solana_movement_store::deferred_decodes(
        pool,
        &state.solana_cluster,
        &address,
    )
    .await
    .map_err(|_| bad_provider())?;
    let coverage_notice = if deferred_signatures > 0 {
        format!(
            "Only signatures already indexed for this address are decoded. {deferred_signatures} signature(s) are deferred because transaction metadata is unavailable or malformed; retryable gaps are handled by the metadata recovery worker. Provider retention and finalized-history limits still apply."
        )
    } else {
        "Only signatures already indexed for this address are decoded. Run address-history indexing first and repeat bounded decode batches to expand coverage. Provider retention and finalized-history limits still apply.".into()
    };

    Ok(Json(DecodeSolanaAddressMovementsResponse {
        chain: "solana",
        cluster: state.solana_cluster.clone(),
        address,
        provider: provider_name,
        checked_signatures,
        newly_decoded_signatures,
        persisted_movements,
        failed_signatures,
        deferred_signatures,
        has_pending_signatures: !remaining.is_empty(),
        coverage_notice,
    }))
}

#[derive(Debug, Deserialize)]
struct SolanaTraceRequest {
    max_depth: Option<u8>,
    max_edges: Option<u16>,
}

async fn trace_solana_address(
    State(state): State<Connections>,
    Path(address): Path<String>,
    Json(request): Json<SolanaTraceRequest>,
) -> Result<Json<crate::indexer::solana_trace::SolanaTraceResult>> {
    if !valid_target(Chain::Solana, "address", &address) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid Solana address.".into(),
        ));
    }
    let limits = crate::indexer::solana_trace::TraceLimits {
        max_depth: request.max_depth.unwrap_or(2),
        max_edges: request.max_edges.unwrap_or(50),
    };
    limits.validate().map_err(|_| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Trace limits must use a depth from 1 to 4 and an edge limit from 1 to 100.".into(),
        )
    })?;
    crate::indexer::solana_coverage::validate_cluster(&state.solana_cluster).map_err(|_| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Unsupported Solana cluster configuration.".into(),
        )
    })?;
    let pool = state.pool.as_ref().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Solana trace persistence is unavailable.".into(),
        )
    })?;
    let result =
        crate::indexer::solana_trace::trace_outgoing(pool, &state.solana_cluster, &address, limits)
            .await
            .map_err(|_| bad_provider())?;
    Ok(Json(result))
}

async fn metadata_gap(
    State(state): State<Connections>,
    Path((chain, signature)): Path<(String, String)>,
) -> Result<Json<Value>> {
    if chain != "solana" || !valid_target(Chain::Solana, "transaction", &signature) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid Solana transaction signature.".into(),
        ));
    }
    let pool = state.pool.as_ref().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Metadata gap persistence is unavailable.".into(),
        )
    })?;
    let gap = crate::indexer::solana_metadata_gaps::get(pool, &state.solana_cluster, &signature)
        .await
        .map_err(|_| bad_provider())?
        .ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                "No metadata gap is recorded for this transaction.".into(),
            )
        })?;
    Ok(Json(serde_json::json!({
        "gap": gap,
        "coverage_warning": "Transaction metadata is incomplete or unavailable from the recorded provider. This does not prove the transaction never existed."
    })))
}

async fn lookup(
    State(state): State<Connections>,
    Path((chain, kind, target)): Path<(String, String, String)>,
) -> Result<Json<Lookup>> {
    let chain = Chain::parse(&chain)?;
    if !valid_target(chain, &kind, &target) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid address or transaction identifier for this chain.".into(),
        ));
    }
    let mut result = match adapters::lookup_with_cluster(
        chain,
        &kind,
        &target,
        state.provider(chain),
        &state.solana_cluster,
    )
    .await
    {
        Ok(result) => {
            if chain == Chain::Solana
                && kind == "transaction"
                && let Some(pool) = &state.pool
            {
                let _ = crate::indexer::solana_metadata_gaps::resolve_with_metadata(
                    pool,
                    &state.solana_cluster,
                    &target,
                    &result.public_data,
                )
                .await;
            }
            result
        }
        Err(error) => {
            if chain == Chain::Solana
                && kind == "transaction"
                && let Some(pool) = &state.pool
            {
                let _ = crate::indexer::solana_metadata_gaps::record(
                    pool,
                    &state.solana_cluster,
                    &target,
                    &state.provider(Chain::Solana).source(),
                    error.0,
                    error.1 == MALFORMED_PROVIDER_MESSAGE,
                )
                .await;
            }
            return Err(error);
        }
    };

    if chain == Chain::Solana
        && kind == "transaction"
        && let Some(pool) = &state.pool
    {
        let transaction: Value = serde_json::from_str(&result.public_data).unwrap_or(Value::Null);
        let slot = transaction
            .get("slot")
            .and_then(Value::as_u64)
            .and_then(|value| i64::try_from(value).ok());
        let observation = if let Some(slot) = slot {
            finalized_blockhash(state.provider(Chain::Solana), slot)
                .await
                .map(|blockhash| (slot, blockhash))
        } else {
            None
        };

        if let Some((slot, blockhash)) = observation {
            let record = crate::indexer::solana_observations::SolanaObservation {
                cluster: state.solana_cluster.clone(),
                signature: target.clone(),
                slot,
                blockhash,
                provider: state.provider(Chain::Solana).source(),
                commitment: "finalized".into(),
                status: "canonical".into(),
                revision: 1,
            };
            match crate::indexer::solana_observations::replace_fork(pool, &record).await {
                Ok(changed) => {
                    result.field(
                        "Persisted finalized observation",
                        if changed { "Recorded or reconciled" } else { "Already current" },
                    );
                    match sqlx::query_as::<_, (i64, String, String, String, String, i64)>(
                        concat!(
                            "SELECT slot, blockhash, provider, commitment, status, revision ",
                            "FROM solana_observations WHERE cluster = $1 AND signature = $2 ",
                            "ORDER BY (status = 'canonical') DESC, observed_at DESC LIMIT 1"
                        ),
                    )
                    .bind(&state.solana_cluster)
                    .bind(&target)
                    .fetch_optional(pool)
                    .await
                    {
                        Ok(Some((slot, blockhash, provider, commitment, status, revision))) => {
                            result.solana_observation = Some(SolanaObservationSummary {
                                cluster: state.solana_cluster.clone(),
                                signature: target.clone(),
                                slot,
                                blockhash,
                                provider,
                                commitment,
                                status,
                                revision,
                            });
                        }
                        Ok(None) => result.notices.push(
                            "The provider-confirmed observation was reconciled, but no persisted observation was returned.".into(),
                        ),
                        Err(_) => result.notices.push(
                            "The provider-confirmed observation was reconciled, but its persisted finality details could not be read.".into(),
                        ),
                    }
                }
                Err(_) => result.notices.push(
                    "The finalized transaction was returned, but its observation could not be persisted or reconciled.".into(),
                ),
            }
        } else {
            result.notices.push(
                "The finalized transaction was returned, but the containing blockhash could not be verified; no canonical observation was persisted.".into(),
            );
        }
    }

    Ok(Json(result))
}
async fn finalized_blockhash(provider: &Provider, slot: i64) -> Option<String> {
    provider
        .rpc(
            "getBlock",
            serde_json::json!([slot, {
                "commitment": "finalized",
                "transactionDetails": "none",
                "rewards": false
            }]),
        )
        .await
        .ok()
        .and_then(|block| block["blockhash"].as_str().map(str::to_owned))
}

fn bad_provider() -> ApiError {
    ApiError(
        StatusCode::BAD_GATEWAY,
        "The chain provider returned an invalid response or is unavailable. Please try again."
            .into(),
    )
}

pub(super) const MALFORMED_PROVIDER_MESSAGE: &str =
    "The chain provider returned malformed data. Please try again.";

fn malformed_provider() -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, MALFORMED_PROVIDER_MESSAGE.into())
}
fn missing() -> ApiError {
    ApiError(
        StatusCode::NOT_FOUND,
        "No data found for this identifier. The provider may not retain its history.".into(),
    )
}
fn scalar(v: &Value) -> Result<String> {
    if let Some(s) = v.as_str() {
        return Ok(s.into());
    }
    if v.is_number() || v.is_boolean() {
        return Ok(v.to_string());
    }
    Err(bad_provider())
}
fn position(v: &Value) -> String {
    scalar(v).unwrap_or_else(|_| "Not available".into())
}
fn amount(v: &Value, decimals: usize, symbol: &str) -> Result<String> {
    let s = scalar(v)?;
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad_provider());
    }
    let padded = format!("{:0>width$}", s, width = decimals + 1);
    let (whole, fraction) = padded.split_at(padded.len() - decimals);
    let fraction = fraction.trim_end_matches('0');
    Ok(format!(
        "{}{}{} {}",
        whole,
        if fraction.is_empty() { "" } else { "." },
        fraction,
        symbol
    ))
}
fn hex(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit())
}
fn base58(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz".contains(&b))
}
fn base58_size(value: &str, size: usize) -> bool {
    if !base58(value) || value.len() > 88 {
        return false;
    }
    let mut bytes = Vec::<u8>::new();
    for ch in value.bytes() {
        let mut carry = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
            .iter()
            .position(|c| *c == ch)
            .unwrap() as u32;
        for byte in &mut bytes {
            carry += u32::from(*byte) * 58;
            *byte = carry as u8;
            carry >>= 8;
        }
        while carry > 0 {
            bytes.push(carry as u8);
            carry >>= 8;
        }
    }
    bytes.len() + value.bytes().take_while(|c| *c == b'1').count() == size
}
fn bech32(value: &str, prefix: &str, min: usize, max: usize) -> bool {
    value.starts_with(prefix)
        && (min..=max).contains(&value.len())
        && value[prefix.len()..]
            .bytes()
            .all(|b| b"023456789acdefghjklmnpqrstuvwxyz".contains(&b))
}
fn valid_target(chain: Chain, kind: &str, target: &str) -> bool {
    if target.len() > 1024 {
        return false;
    }
    if kind == "transaction" {
        return match chain {
            Chain::Solana => base58_size(target, 64),
            _ => hex(target, 64, 64),
        };
    }
    if kind != "address" {
        return false;
    }
    match chain {
        Chain::Solana => base58_size(target, 32),
        Chain::Bitcoin => {
            ((target.starts_with('1') || target.starts_with('3'))
                && (26..=35).contains(&target.len())
                && base58(target))
                || bech32(target, "bc1", 14, 90)
        }
        Chain::Zcash => {
            ((target.starts_with("t1") || target.starts_with("t3"))
                && target.len() == 35
                && base58(target))
                || (target.starts_with("zc") && target.len() == 95 && base58(target))
                || bech32(target, "zs", 78, 78)
                || bech32(target, "u1", 20, 1024)
        }
        Chain::Monero => {
            (target.starts_with('4') || target.starts_with('8'))
                && [95, 106].contains(&target.len())
                && base58(target)
        }
    }
}
