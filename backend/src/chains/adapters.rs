use super::provider::Provider;
use super::{
    Chain, Lookup, RelatedTransaction, Result, amount, bad_provider, malformed_provider, missing,
    position, scalar,
};
use crate::api::error::ApiError;
use axum::http::StatusCode;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub async fn status(chain: Chain, provider: &Provider) -> Result<String> {
    let value = match chain {
        Chain::Solana => {
            provider
                .rpc("getSlot", json!([{"commitment":"finalized"}]))
                .await?
        }
        Chain::Bitcoin => provider.rest("/blocks/tip/height", None).await?,
        Chain::Zcash => provider.rpc("getblockchaininfo", json!([])).await?["blocks"].clone(),
        Chain::Monero => {
            let data = provider.rest("/get_info", None).await?;
            if data["status"] != "OK" {
                return Err(bad_provider());
            }
            data["height"].clone()
        }
    };
    scalar(&value)
}

pub(super) async fn lookup_with_cluster(
    chain: Chain,
    kind: &str,
    target: &str,
    provider: &Provider,
    solana_cluster: &str,
) -> Result<Lookup> {
    match chain {
        Chain::Solana => solana(kind, target, provider, solana_cluster).await,
        Chain::Bitcoin => bitcoin(kind, target, provider).await,
        Chain::Zcash => zcash(kind, target, provider).await,
        Chain::Monero => monero(kind, target, provider).await,
    }
}
fn rows(value: &Value) -> Result<&Vec<Value>> {
    value.as_array().ok_or_else(bad_provider)
}
fn found(value: Value) -> Result<Value> {
    if value.is_null() {
        Err(missing())
    } else if !value.is_object() {
        Err(bad_provider())
    } else {
        Ok(value)
    }
}
fn history_error(result: &mut Lookup) {
    result.notices.push("Activity could not be loaded. The balance or details shown above are still available; retry to request activity again.".into());
}

const SOLANA_SIGNATURE_PAGE_SIZE: u64 = 1000;

pub(super) struct SolanaSignaturePage {
    pub(super) transactions: Vec<RelatedTransaction>,
    pub(super) next_cursor: Option<String>,
    pub(super) has_more: bool,
}

pub(super) fn parse_solana_signature_page(value: &Value) -> Result<SolanaSignaturePage> {
    let items = rows(value)?;
    if items.len() > SOLANA_SIGNATURE_PAGE_SIZE as usize {
        return Err(malformed_provider());
    }

    let mut transactions = Vec::with_capacity(items.len());
    for item in items {
        let signature = item
            .get("signature")
            .and_then(Value::as_str)
            .filter(|signature| super::base58_size(signature, 64))
            .ok_or_else(malformed_provider)?;
        let slot = item
            .get("slot")
            .and_then(Value::as_u64)
            .ok_or_else(malformed_provider)?;
        transactions.push(RelatedTransaction {
            hash: signature.to_owned(),
            status: if item.get("err").is_some_and(Value::is_null) {
                "Success"
            } else {
                "Failed"
            }
            .into(),
            position: slot.to_string(),
        });
    }

    let has_more = transactions.len() == SOLANA_SIGNATURE_PAGE_SIZE as usize;
    let next_cursor = if has_more {
        transactions
            .last()
            .map(|transaction| transaction.hash.clone())
    } else {
        None
    };

    Ok(SolanaSignaturePage {
        transactions,
        next_cursor,
        has_more,
    })
}

pub async fn get_solana_signature_page(
    provider: &Provider,
    address: &str,
    before: Option<&str>,
    limit: u64,
) -> Result<SolanaSignaturePage> {
    if !super::base58_size(address, 32)
        || !(1..=SOLANA_SIGNATURE_PAGE_SIZE).contains(&limit)
        || before.is_some_and(|cursor| !super::base58_size(cursor, 64))
    {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Invalid Solana address-history pagination parameters.".into(),
        ));
    }

    let mut config = json!({
        "limit": limit,
        "commitment": "finalized"
    });
    if let Some(cursor) = before {
        config["before"] = Value::String(cursor.to_owned());
    }

    let response = provider
        .rpc("getSignaturesForAddress", json!([address, config]))
        .await?;
    let mut page = parse_solana_signature_page(&response)?;
    page.has_more = page.transactions.len() == limit as usize;
    page.next_cursor = if page.has_more {
        page.transactions
            .last()
            .map(|transaction| transaction.hash.clone())
    } else {
        None
    };
    Ok(page)
}

type TokenBalanceKey = (u64, String);
type TokenBalances = BTreeMap<TokenBalanceKey, (u64, u8, String)>;

fn solana_token_balances(meta: &Value, key: &str) -> Result<Option<TokenBalances>> {
    let Some(value) = meta.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let entries = rows(value)?;
    let mut balances = BTreeMap::new();
    for entry in entries {
        let account_index = entry["accountIndex"].as_u64().ok_or_else(bad_provider)?;
        let mint = entry["mint"]
            .as_str()
            .filter(|mint| !mint.is_empty())
            .ok_or_else(bad_provider)?;
        let owner = match entry.get("owner") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(owner)) => owner.clone(),
            Some(_) => return Err(bad_provider()),
        };
        let amount = entry["uiTokenAmount"]["amount"]
            .as_str()
            .ok_or_else(bad_provider)?
            .parse::<u64>()
            .map_err(|_| bad_provider())?;
        let decimals = entry["uiTokenAmount"]["decimals"]
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .ok_or_else(bad_provider)?;
        if balances
            .insert((account_index, mint.to_owned()), (amount, decimals, owner))
            .is_some()
        {
            return Err(bad_provider());
        }
    }
    Ok(Some(balances))
}

fn format_signed_token_amount(amount: i128, decimals: u8) -> String {
    let negative = amount < 0;
    let digits = amount.unsigned_abs().to_string();
    let decimals = usize::from(decimals);
    let padded = format!("{digits:0>width$}", width = decimals + 1);
    let (whole, fraction) = padded.split_at(padded.len() - decimals);
    let fraction = fraction.trim_end_matches('0');
    format!(
        "{}{}{}{}",
        if negative { "-" } else { "+" },
        whole,
        if fraction.is_empty() { "" } else { "." },
        fraction
    )
}

pub(super) fn append_solana_token_balance_changes(
    result: &mut Lookup,
    transaction: &Value,
) -> Result<()> {
    let Some(meta) = transaction.get("meta").filter(|value| value.is_object()) else {
        return Ok(());
    };
    let (Some(pre), Some(post)) = (
        solana_token_balances(meta, "preTokenBalances")?,
        solana_token_balances(meta, "postTokenBalances")?,
    ) else {
        return Ok(());
    };

    let mut mint_decimals = BTreeMap::new();
    for ((_, mint), (_, decimals, _)) in pre.iter().chain(post.iter()) {
        if mint_decimals
            .insert(mint, *decimals)
            .is_some_and(|previous| previous != *decimals)
        {
            return Err(bad_provider());
        }
    }

    let keys: std::collections::BTreeSet<_> = pre.keys().chain(post.keys()).cloned().collect();
    let mut changes = 0;
    for (account_index, mint) in keys {
        let before = pre.get(&(account_index, mint.clone()));
        let after = post.get(&(account_index, mint.clone()));
        let decimals = before
            .map(|value| value.1)
            .or_else(|| after.map(|value| value.1))
            .ok_or_else(bad_provider)?;
        if before.is_some_and(|value| value.1 != decimals)
            || after.is_some_and(|value| value.1 != decimals)
        {
            return Err(bad_provider());
        }
        let before_owner = before.map(|value| value.2.as_str()).unwrap_or_default();
        let after_owner = after.map(|value| value.2.as_str()).unwrap_or_default();
        if !before_owner.is_empty() && !after_owner.is_empty() && before_owner != after_owner {
            return Err(bad_provider());
        }
        let owner = if after_owner.is_empty() {
            before_owner
        } else {
            after_owner
        };
        let delta = i128::from(after.map(|value| value.0).unwrap_or(0))
            - i128::from(before.map(|value| value.0).unwrap_or(0));
        if delta == 0 {
            continue;
        }
        result.field(
            "SPL token account balance change",
            format!(
                "Mint {mint}; account index {account_index}; owner {}; net change {}",
                if owner.is_empty() {
                    "unavailable"
                } else {
                    owner
                },
                format_signed_token_amount(delta, decimals)
            ),
        );
        changes += 1;
    }
    if changes > 0 {
        result.notices.push(
            "SPL token values are per-account net balance changes, not proof of direct transfers or wallet ownership."
                .into(),
        );
    }
    Ok(())
}

fn append_solana_native_instruction(
    result: &mut Lookup,
    instruction: &Value,
    location: &str,
) -> Result<bool> {
    if instruction.get("program").and_then(Value::as_str) != Some("system") {
        return Ok(false);
    }
    let Some(parsed) = instruction.get("parsed") else {
        return Ok(false);
    };
    if parsed.get("type").and_then(Value::as_str) != Some("transfer") {
        return Ok(false);
    }
    let info = parsed
        .get("info")
        .filter(|value| value.is_object())
        .ok_or_else(bad_provider)?;
    let source = info
        .get("source")
        .and_then(Value::as_str)
        .ok_or_else(bad_provider)?;
    let destination = info
        .get("destination")
        .and_then(Value::as_str)
        .ok_or_else(bad_provider)?;
    let lamports = info
        .get("lamports")
        .and_then(Value::as_u64)
        .ok_or_else(bad_provider)?;
    result.field(
        "Executed native SOL transfer",
        format!(
            "{location}; source {source}; destination {destination}; amount {}",
            amount(&json!(lamports.to_string()), 9, "SOL")?
        ),
    );
    Ok(true)
}

fn solana_closed_account_refund(transaction: &Value, account: &str) -> Result<Option<u64>> {
    let Some(meta) = transaction.get("meta").filter(|value| value.is_object()) else {
        return Ok(None);
    };
    let (Some(pre), Some(post), Some(keys)) = (
        meta.get("preBalances").and_then(Value::as_array),
        meta.get("postBalances").and_then(Value::as_array),
        transaction
            .pointer("/transaction/message/accountKeys")
            .and_then(Value::as_array),
    ) else {
        return Ok(None);
    };
    if pre.len() != keys.len() || post.len() != keys.len() {
        return Err(bad_provider());
    }

    let mut account_index = None;
    for (index, key) in keys.iter().enumerate() {
        let address = key
            .as_str()
            .or_else(|| key.get("pubkey").and_then(Value::as_str))
            .ok_or_else(bad_provider)?;
        if address == account && account_index.replace(index).is_some() {
            return Err(bad_provider());
        }
    }
    let Some(index) = account_index else {
        return Ok(None);
    };
    let before = pre[index].as_u64().ok_or_else(bad_provider)?;
    let after = post[index].as_u64().ok_or_else(bad_provider)?;

    // The closed account's pre-balance is returned to its close destination.
    // It can include wrapped SOL, so it is not necessarily rent alone.
    Ok((before > 0 && after == 0).then_some(before))
}

fn append_solana_lifecycle_instruction(
    result: &mut Lookup,
    instruction: &Value,
    location: &str,
    transaction: &Value,
) -> Result<bool> {
    let program = instruction.get("program").and_then(Value::as_str);
    let Some(parsed) = instruction.get("parsed") else {
        return Ok(false);
    };
    let instruction_type = parsed.get("type").and_then(Value::as_str);
    let info = parsed.get("info").filter(|value| value.is_object());

    if program == Some("system")
        && ["createAccount", "createAccountWithSeed"].contains(&instruction_type.unwrap_or(""))
    {
        let info = info.ok_or_else(bad_provider)?;
        let source = info
            .get("source")
            .and_then(Value::as_str)
            .ok_or_else(bad_provider)?;
        let account = info
            .get("newAccount")
            .and_then(Value::as_str)
            .ok_or_else(bad_provider)?;
        let lamports = info
            .get("lamports")
            .and_then(Value::as_u64)
            .ok_or_else(bad_provider)?;
        result.field(
            "Executed SOL account creation funding",
            format!(
                "{location}; source {source}; new account {account}; funded with {}",
                amount(&json!(lamports.to_string()), 9, "SOL")?
            ),
        );
        return Ok(true);
    }

    if program.is_some_and(|name| ["spl-token", "spl-token-2022"].contains(&name))
        && instruction_type == Some("closeAccount")
    {
        let program = program.ok_or_else(bad_provider)?;
        let info = info.ok_or_else(bad_provider)?;
        let account = info
            .get("account")
            .and_then(Value::as_str)
            .ok_or_else(bad_provider)?;
        let destination = info
            .get("destination")
            .and_then(Value::as_str)
            .ok_or_else(bad_provider)?;
        let refund = solana_closed_account_refund(transaction, account)?;
        let refund_evidence = match refund {
            Some(lamports) => format!(
                "reclaimed {} ({lamports} lamports)",
                amount(&json!(lamports.to_string()), 9, "SOL")?
            ),
            None => "reclaimed amount unavailable from balance metadata".into(),
        };
        result.field(
            "Executed token account closure",
            format!(
                "{program}; {location}; closed account {account}; refund destination {destination}; {refund_evidence}"
            ),
        );
        return Ok(true);
    }
    Ok(false)
}

pub(super) fn append_solana_account_lifecycle(
    result: &mut Lookup,
    transaction: &Value,
) -> Result<()> {
    let Some(meta) = transaction.get("meta").filter(|value| value.is_object()) else {
        return Ok(());
    };
    if !meta.get("err").is_some_and(Value::is_null) {
        return Ok(());
    }
    let Some(instructions) = transaction
        .get("transaction")
        .and_then(|value| value.get("message"))
        .and_then(|value| value.get("instructions"))
    else {
        return Ok(());
    };
    let mut lifecycle = 0;
    for (index, instruction) in rows(instructions)?.iter().enumerate() {
        if append_solana_lifecycle_instruction(
            result,
            instruction,
            &format!("instruction {index}"),
            transaction,
        )? {
            lifecycle += 1;
        }
    }
    if let Some(groups) = meta
        .get("innerInstructions")
        .filter(|value| !value.is_null())
    {
        for group in rows(groups)? {
            let parent_index = group
                .get("index")
                .and_then(Value::as_u64)
                .ok_or_else(bad_provider)?;
            for (inner_index, instruction) in
                rows(group.get("instructions").ok_or_else(bad_provider)?)?
                    .iter()
                    .enumerate()
            {
                if append_solana_lifecycle_instruction(
                    result,
                    instruction,
                    &format!("inner instruction {parent_index}:{inner_index}"),
                    transaction,
                )? {
                    lifecycle += 1;
                }
            }
        }
    }
    if lifecycle > 0 {
        result.notices.push(
            "Account creation funding and token-account closure are classified separately from transfers. Closure refund amounts require balance-delta evidence and are not inferred from the instruction alone.".into(),
        );
    }
    Ok(())
}

pub(super) fn append_solana_native_transfers(
    result: &mut Lookup,
    transaction: &Value,
) -> Result<()> {
    let Some(meta) = transaction.get("meta").filter(|value| value.is_object()) else {
        return Ok(());
    };
    if !meta.get("err").is_some_and(Value::is_null) {
        return Ok(());
    }
    let Some(instructions) = transaction
        .get("transaction")
        .and_then(|value| value.get("message"))
        .and_then(|value| value.get("instructions"))
    else {
        return Ok(());
    };
    let mut transfers = 0;
    for (index, instruction) in rows(instructions)?.iter().enumerate() {
        if append_solana_native_instruction(result, instruction, &format!("instruction {index}"))? {
            transfers += 1;
        }
    }
    if let Some(groups) = meta
        .get("innerInstructions")
        .filter(|value| !value.is_null())
    {
        for group in rows(groups)? {
            let parent_index = group
                .get("index")
                .and_then(Value::as_u64)
                .ok_or_else(bad_provider)?;
            for (inner_index, instruction) in
                rows(group.get("instructions").ok_or_else(bad_provider)?)?
                    .iter()
                    .enumerate()
            {
                if append_solana_native_instruction(
                    result,
                    instruction,
                    &format!("inner instruction {parent_index}:{inner_index}"),
                )? {
                    transfers += 1;
                }
            }
        }
    }
    if transfers > 0 {
        result.notices.push(
            "Native SOL transfers are parsed from successful System Program instructions; amounts are exact lamports converted for display."
                .into(),
        );
    }
    Ok(())
}

fn token_metadata_source(
    source: Option<crate::indexer::solana::TokenMetadataSource>,
) -> &'static str {
    match source {
        Some(crate::indexer::solana::TokenMetadataSource::Instruction) => "instruction",
        Some(crate::indexer::solana::TokenMetadataSource::TransactionTokenBalances) => {
            "transaction token balances"
        }
        None => "unavailable",
    }
}

pub(super) fn append_solana_token_transfers(
    result: &mut Lookup,
    transaction: &Value,
    solana_cluster: &str,
) -> Result<()> {
    let Some(meta) = transaction.get("meta").filter(|value| value.is_object()) else {
        return Ok(());
    };
    // Failed transactions record attempted instructions, not executed transfers.
    if !meta.get("err").is_some_and(Value::is_null) {
        return Ok(());
    }
    if !transaction
        .pointer("/transaction/message/instructions")
        .is_some_and(Value::is_array)
    {
        return Ok(());
    }

    let transfers = crate::indexer::solana::parse_token_transfers(transaction, solana_cluster)
        .map_err(|_| bad_provider())?;
    let unresolved = transfers
        .iter()
        .filter(|transfer| transfer.mint.is_none() || transfer.decimals.is_none())
        .count();

    for transfer in &transfers {
        let location = match transfer.inner_instruction_index {
            Some(inner_index) => format!(
                "inner instruction {}:{inner_index}",
                transfer.instruction_index
            ),
            None => format!("instruction {}", transfer.instruction_index),
        };
        result.field(
            "Executed SPL token instruction",
            format!(
                "{} {}; network {}; {location}; source {}; destination {}; mint {}; raw amount {}; decimals {}; mint source {}; decimals source {}",
                transfer.program,
                transfer.instruction_type,
                transfer.network,
                transfer.source,
                transfer.destination,
                transfer.mint.as_deref().unwrap_or("unavailable"),
                transfer.amount,
                transfer
                    .decimals
                    .map_or_else(|| "unavailable".into(), |value| value.to_string()),
                token_metadata_source(transfer.mint_source),
                token_metadata_source(transfer.decimals_source),
            ),
        );
    }

    if !transfers.is_empty() {
        result.notices.push(
            "Parsed SPL Token and Token-2022 instructions are instruction-level evidence. Raw amounts are base units; transfer instructions are shown only for successful transactions."
                .into(),
        );
    }
    if unresolved > 0 {
        result.notices.push(format!(
            "{unresolved} SPL token transfer(s) have incomplete mint or decimal metadata. Missing values were not inferred from symbols, names, logos, or floating-point amounts."
        ));
    }
    Ok(())
}

fn validate_solana_transaction(value: &Value) -> Result<()> {
    if !value.is_object() || value.get("slot").and_then(Value::as_u64).is_none() {
        return Err(malformed_provider());
    }
    if value
        .get("transaction")
        .filter(|transaction| !transaction.is_null())
        .is_some_and(|transaction| {
            !transaction.is_object()
                || transaction
                    .get("message")
                    .filter(|message| !message.is_null())
                    .is_some_and(|message| {
                        !message.is_object()
                            || message
                                .get("instructions")
                                .filter(|instructions| !instructions.is_null())
                                .is_some_and(|instructions| !instructions.is_array())
                    })
        })
    {
        return Err(malformed_provider());
    }
    if let Some(meta) = value.get("meta").filter(|meta| !meta.is_null()) {
        if !meta.is_object() {
            return Err(malformed_provider());
        }
        if meta
            .get("err")
            .is_some_and(|error| !error.is_null() && !error.is_object())
        {
            return Err(malformed_provider());
        }
        for field in [
            "preBalances",
            "postBalances",
            "innerInstructions",
            "preTokenBalances",
            "postTokenBalances",
        ] {
            if meta
                .get(field)
                .is_some_and(|value| !value.is_null() && !value.is_array())
            {
                return Err(malformed_provider());
            }
        }
        if meta
            .get("fee")
            .is_some_and(|fee| !fee.is_null() && fee.as_u64().is_none())
        {
            return Err(malformed_provider());
        }
    }
    Ok(())
}

pub(super) async fn solana_transaction(signature: &str, provider: &Provider) -> Result<Value> {
    const MAX_ATTEMPTS: u32 = 3;

    for attempt in 0..MAX_ATTEMPTS {
        let response = provider
            .rpc(
                "getTransaction",
                json!([signature, {
                    "encoding": "jsonParsed",
                    "commitment": "finalized",
                    "maxSupportedTransactionVersion": 1
                }]),
            )
            .await;

        match response {
            Ok(value) if value.is_null() && attempt + 1 < MAX_ATTEMPTS => {
                tokio::time::sleep(std::time::Duration::from_millis(100 * (attempt + 1) as u64))
                    .await;
            }
            Ok(value) if value.is_null() => return Err(missing()),
            Ok(value) => {
                if !value.is_object() {
                    return Err(malformed_provider());
                }
                validate_solana_transaction(&value)?;
                return Ok(value);
            }
            Err(error)
                if error.0 == StatusCode::BAD_GATEWAY
                    && error.1 != super::MALFORMED_PROVIDER_MESSAGE
                    && attempt + 1 < MAX_ATTEMPTS =>
            {
                tokio::time::sleep(std::time::Duration::from_millis(100 * (attempt + 1) as u64))
                    .await;
            }
            Err(error) => return Err(error),
        }
    }

    Err(missing())
}

async fn solana(kind: &str, target: &str, p: &Provider, solana_cluster: &str) -> Result<Lookup> {
    const COMMITMENT: &str = "finalized";

    if kind == "address" {
        let data = p
            .rpc("getBalance", json!([target, {"commitment": COMMITMENT}]))
            .await?;
        let balance = amount(&data["value"], 9, "SOL")?;
        let mut result = Lookup::new(Chain::Solana, kind, target, data);
        result.field("Finalized native balance", balance);
        result.field("Requested commitment", COMMITMENT);
        result.notices.push(
            "The requested commitment is provider-reported context; fork canonicality is not independently verified.".into(),
        );

        match get_solana_signature_page(p, target, None, 20).await {
            Ok(page) => result.transactions.extend(page.transactions),
            Err(_) => history_error(&mut result),
        }
        return Ok(result);
    }

    let data = solana_transaction(target, p).await?;
    let slot = scalar(&data["slot"]).map_err(|_| malformed_provider())?;
    let status = match data.get("meta").and_then(|meta| meta.get("err")) {
        Some(Value::Null) => "Success",
        Some(_) => "Failed",
        None => "Execution status unavailable",
    };
    let fee = data["meta"]["fee"]
        .as_u64()
        .map(|lamports| {
            amount(&json!(lamports.to_string()), 9, "SOL").map(|display| (lamports, display))
        })
        .transpose()
        .map_err(|_| malformed_provider())?;
    let mut result = Lookup::new(Chain::Solana, kind, target, data.clone());
    result.field("Slot", slot);
    result.field("Status", status);
    result.field("Requested commitment", COMMITMENT);
    result.notices.push(
        "The requested commitment is provider-reported context, not an independent verification of fork canonicality.".into(),
    );
    if status == "Execution status unavailable" {
        result.notices.push("Transaction metadata or execution error status is missing; success, failure, fees, and token movements cannot be fully verified.".into());
    }
    let mut missing_metadata = Vec::new();
    if !data
        .pointer("/transaction/message")
        .is_some_and(Value::is_object)
    {
        missing_metadata.push("transaction message");
    } else if !data
        .pointer("/transaction/message/instructions")
        .is_some_and(Value::is_array)
    {
        missing_metadata.push("message instructions");
    }
    if let Some(meta) = data.get("meta").filter(|value| value.is_object()) {
        for field in [
            "fee",
            "preBalances",
            "postBalances",
            "innerInstructions",
            "preTokenBalances",
            "postTokenBalances",
        ] {
            if meta.get(field).is_none_or(Value::is_null) {
                missing_metadata.push(field);
            }
        }
    } else {
        missing_metadata.push("transaction metadata");
    }
    if !missing_metadata.is_empty() {
        result.notices.push(format!(
            "Partial transaction metadata: {} were not supplied by the provider. Missing values are not interpreted as zero, and transfer evidence may be incomplete.",
            missing_metadata.join(", ")
        ));
    }
    if let Some((lamports, fee)) = fee {
        result.field("Transaction fee", format!("{fee} ({lamports} lamports)"));
        result.notices.push(
            "The transaction fee is a network charge paid by the fee payer; it is separate from transfer instructions and account lifecycle funding."
                .into(),
        );
    }
    if let Some(key) = data
        .pointer("/transaction/message/accountKeys/0")
        .and_then(|key| {
            key.as_str()
                .or_else(|| key.get("pubkey").and_then(Value::as_str))
        })
    {
        result.field("Fee payer", key);
    }
    append_solana_account_lifecycle(&mut result, &data).map_err(|_| malformed_provider())?;
    append_solana_native_transfers(&mut result, &data).map_err(|_| malformed_provider())?;
    append_solana_token_balance_changes(&mut result, &data).map_err(|_| malformed_provider())?;
    append_solana_token_transfers(&mut result, &data, solana_cluster)
        .map_err(|_| malformed_provider())?;
    Ok(result)
}

async fn bitcoin(kind: &str, target: &str, p: &Provider) -> Result<Lookup> {
    if kind == "address" {
        let data = found(p.rest(&format!("/address/{target}"), None).await?)?;
        let balance = |key: &str| -> Result<i128> {
            let stats = &data[key];
            Ok(
                i128::from(stats["funded_txo_sum"].as_u64().ok_or_else(bad_provider)?)
                    - i128::from(stats["spent_txo_sum"].as_u64().ok_or_else(bad_provider)?),
            )
        };
        let confirmed = balance("chain_stats")?;
        let unconfirmed = balance("mempool_stats")?;
        if confirmed < 0 {
            return Err(bad_provider());
        }
        let mut result = Lookup::new(Chain::Bitcoin, kind, target, data.clone());
        result.field(
            "Confirmed balance",
            amount(&json!(confirmed.to_string()), 8, "BTC")?,
        );
        result.field(
            "Unconfirmed balance change",
            format!(
                "{}{}",
                if unconfirmed < 0 { "-" } else { "+" },
                amount(&json!(unconfirmed.abs().to_string()), 8, "BTC")?
            ),
        );
        match p
            .rest(&format!("/address/{target}/txs"), None)
            .await
            .and_then(|v| Ok(rows(&v)?.clone()))
        {
            Ok(items) => {
                for tx in items.into_iter().take(75) {
                    result.transactions.push(RelatedTransaction {
                        hash: scalar(&tx["txid"])?,
                        status: if tx["status"]["confirmed"] == true {
                            "Confirmed"
                        } else {
                            "Unconfirmed"
                        }
                        .into(),
                        position: position(&tx["status"]["block_height"]),
                    });
                }
            }
            Err(_) => history_error(&mut result),
        }
        return Ok(result);
    }
    let data = found(p.rest(&format!("/tx/{target}"), None).await?)?;
    scalar(&data["txid"])?;
    let confirmed = data["status"]["confirmed"]
        .as_bool()
        .ok_or_else(bad_provider)?;
    let mut result = Lookup::new(Chain::Bitcoin, kind, target, data.clone());
    result.field(
        "Status",
        if confirmed {
            "Confirmed"
        } else {
            "Unconfirmed"
        },
    );
    result.field("Block", position(&data["status"]["block_height"]));
    result.field("Fee", amount(&data["fee"], 8, "BTC")?);
    result.field("Inputs", rows(&data["vin"])?.len());
    result.field("Outputs", rows(&data["vout"])?.len());
    result.notices.push("Inputs and outputs can include change. They do not by themselves establish wallet ownership.".into());
    Ok(result)
}
async fn zcash(kind: &str, target: &str, p: &Provider) -> Result<Lookup> {
    if kind == "address" {
        let method = if target.starts_with("u1") {
            "z_listunifiedreceivers"
        } else if target.starts_with('t') {
            "validateaddress"
        } else {
            "z_validateaddress"
        };
        let data = p.rpc(method, json!([target])).await?;
        if method == "z_listunifiedreceivers" {
            if !data.is_object() || data.as_object().is_none_or(|v| v.is_empty()) {
                return Err(bad_provider());
            }
        } else {
            match data["isvalid"].as_bool() {
                Some(true) => (),
                Some(false) => {
                    return Err(ApiError(
                        StatusCode::BAD_REQUEST,
                        "The Zcash node rejected this address.".into(),
                    ));
                }
                None => return Err(bad_provider()),
            }
        }
        let public = json!({"address":target,"isvalid":true});
        let mut result = Lookup::new(Chain::Zcash, kind, target, public);
        result.field("Address format", "Validated by node");
        result.field(
            "Balance and history",
            "Unavailable through this node connection",
        );
        return Ok(result);
    }
    let data = found(p.rpc("getrawtransaction", json!([target, 1])).await?)?;
    scalar(&data["txid"])?;
    let mut result = Lookup::new(Chain::Zcash, kind, target, data.clone());
    result.field("Confirmations", position(&data["confirmations"]));
    result.field("Block hash", position(&data["blockhash"]));
    result.field("Transparent outputs", rows(&data["vout"])?.len());
    result.notices.push("Shielded commitments and ciphertext are not decoded transfers. Hidden amounts must not be interpreted as zero.".into());
    Ok(result)
}
async fn monero(kind: &str, target: &str, p: &Provider) -> Result<Lookup> {
    if kind == "address" {
        let mut result = Lookup::new(Chain::Monero, kind, target, Value::Null);
        result.field("Public address lookup", "Not supported by Monero");
        result.notices.push("Only the identifier's format was checked, not its checksum. No address was sent to the daemon. Connection status is available on the Chains page.".into());
        return Ok(result);
    }
    let data = p
        .rest(
            "/get_transactions",
            Some(json!({"txs_hashes":[target],"decode_as_json":true,"prune":true})),
        )
        .await?;
    if data["status"] != "OK" {
        return Err(bad_provider());
    }
    if data["missed_tx"]
        .as_array()
        .is_some_and(|items| !items.is_empty())
    {
        return Err(missing());
    }
    let tx = rows(&data["txs"])?.first().ok_or_else(missing)?;
    scalar(&tx["tx_hash"])?;
    let in_pool = tx["in_pool"].as_bool().ok_or_else(bad_provider)?;
    let mut result = Lookup::new(Chain::Monero, kind, target, tx.clone());
    result.field(
        "Status",
        if in_pool {
            "In transaction pool"
        } else {
            "Mined"
        },
    );
    result.field(
        "Block",
        if in_pool {
            "Pending".into()
        } else {
            position(&tx["block_height"])
        },
    );
    result.field("Confirmations", position(&tx["confirmations"]));
    result.field(
        "Sender / recipient / RingCT amounts",
        "Not publicly visible",
    );
    Ok(result)
}
