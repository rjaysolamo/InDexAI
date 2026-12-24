use anyhow::Result;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenMetadataSource {
    Instruction,
    TransactionTokenBalances,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SolanaTokenTransfer {
    pub signature: String,
    pub slot: u64,
    pub network: String,
    pub program: String,
    pub instruction_type: String,
    pub source: String,
    pub destination: String,
    pub mint: Option<String>,
    pub mint_source: Option<TokenMetadataSource>,
    pub amount: String,
    pub decimals: Option<u8>,
    pub decimals_source: Option<TokenMetadataSource>,
    pub instruction_index: usize,
    pub inner_instruction_index: Option<usize>,
}

pub fn parse_token_transfers(
    transaction: &Value,
    network: &str,
) -> Result<Vec<SolanaTokenTransfer>> {
    if network.trim().is_empty() {
        anyhow::bail!("missing Solana network identity");
    }
    let Some(meta) = transaction.get("meta").filter(|value| value.is_object()) else {
        return Ok(Vec::new());
    };
    if !meta.get("err").is_some_and(Value::is_null) {
        return Ok(Vec::new());
    }

    let signature = transaction
        .pointer("/transaction/signatures/0")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing Solana transaction signature"))?;
    let slot = transaction
        .get("slot")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("missing Solana transaction slot"))?;
    let instructions = transaction
        .pointer("/transaction/message/instructions")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("missing Solana message instructions"))?;

    let mut transfers = Vec::new();
    for (instruction_index, instruction) in instructions.iter().enumerate() {
        parse_instruction(
            instruction,
            signature,
            slot,
            network,
            instruction_index,
            None,
            &mut transfers,
        )?;
    }

    if let Some(groups) = meta
        .get("innerInstructions")
        .filter(|value| !value.is_null())
    {
        let groups = groups
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("invalid inner instructions"))?;
        for group in groups {
            let parent_index = group
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .ok_or_else(|| anyhow::anyhow!("invalid inner instruction parent index"))?;
            let instructions = group
                .get("instructions")
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow::anyhow!("invalid inner instructions"))?;
            for (inner_index, instruction) in instructions.iter().enumerate() {
                parse_instruction(
                    instruction,
                    signature,
                    slot,
                    network,
                    parent_index,
                    Some(inner_index),
                    &mut transfers,
                )?;
            }
        }
    }
    resolve_token_balance_metadata(transaction, &mut transfers)?;
    Ok(transfers)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TokenAccountMetadata {
    mint: String,
    decimals: u8,
}

fn resolve_token_balance_metadata(
    transaction: &Value,
    transfers: &mut [SolanaTokenTransfer],
) -> Result<()> {
    let Some(meta) = transaction.get("meta").filter(|value| value.is_object()) else {
        return Ok(());
    };
    let Some(account_keys) = transaction
        .pointer("/transaction/message/accountKeys")
        .and_then(Value::as_array)
    else {
        return Ok(());
    };

    let mut account_indices = BTreeMap::new();
    for (index, key) in account_keys.iter().enumerate() {
        let address = key
            .as_str()
            .or_else(|| key.get("pubkey").and_then(Value::as_str))
            .filter(|address| !address.is_empty())
            .ok_or_else(|| anyhow::anyhow!("invalid Solana account key"))?;
        if account_indices.insert(address, index).is_some() {
            anyhow::bail!("duplicate Solana account key");
        }
    }

    let mut token_accounts = BTreeMap::new();
    let mut mint_decimals = BTreeMap::new();
    for field in ["preTokenBalances", "postTokenBalances"] {
        let Some(value) = meta.get(field) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        let entries = value
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("invalid Solana token balance metadata"))?;
        for entry in entries {
            let account_index = entry
                .get("accountIndex")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .filter(|index| *index < account_keys.len())
                .ok_or_else(|| anyhow::anyhow!("invalid token account index"))?;
            let mint = entry
                .get("mint")
                .and_then(Value::as_str)
                .filter(|mint| !mint.is_empty())
                .ok_or_else(|| anyhow::anyhow!("missing token balance mint"))?;
            entry
                .pointer("/uiTokenAmount/amount")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("missing raw token balance amount"))?
                .parse::<u64>()
                .map_err(|_| anyhow::anyhow!("invalid raw token balance amount"))?;
            let decimals = entry
                .pointer("/uiTokenAmount/decimals")
                .and_then(Value::as_u64)
                .and_then(|value| u8::try_from(value).ok())
                .ok_or_else(|| anyhow::anyhow!("invalid token balance decimals"))?;
            if mint_decimals
                .insert(mint, decimals)
                .is_some_and(|previous| previous != decimals)
            {
                anyhow::bail!("conflicting decimals for token mint");
            }
            let metadata = TokenAccountMetadata {
                mint: mint.to_owned(),
                decimals,
            };
            if token_accounts
                .insert(account_index, metadata.clone())
                .is_some_and(|previous| previous != metadata)
            {
                anyhow::bail!("conflicting token account metadata");
            }
        }
    }

    for transfer in transfers {
        let source_metadata = account_indices
            .get(transfer.source.as_str())
            .and_then(|index| token_accounts.get(index));
        let destination_metadata = account_indices
            .get(transfer.destination.as_str())
            .and_then(|index| token_accounts.get(index));
        if source_metadata
            .zip(destination_metadata)
            .is_some_and(|(source, destination)| source != destination)
        {
            anyhow::bail!("SPL transfer token accounts have conflicting metadata");
        }
        let Some(metadata) = source_metadata.or(destination_metadata) else {
            continue;
        };
        if transfer
            .mint
            .as_ref()
            .is_some_and(|mint| mint != &metadata.mint)
            || transfer
                .decimals
                .is_some_and(|decimals| decimals != metadata.decimals)
        {
            anyhow::bail!("SPL instruction conflicts with token balance metadata");
        }
        if transfer.mint.is_none() {
            transfer.mint = Some(metadata.mint.clone());
            transfer.mint_source = Some(TokenMetadataSource::TransactionTokenBalances);
        }
        if transfer.decimals.is_none() {
            transfer.decimals = Some(metadata.decimals);
            transfer.decimals_source = Some(TokenMetadataSource::TransactionTokenBalances);
        }
    }
    Ok(())
}

fn parse_instruction(
    instruction: &Value,
    signature: &str,
    slot: u64,
    network: &str,
    instruction_index: usize,
    inner_instruction_index: Option<usize>,
    transfers: &mut Vec<SolanaTokenTransfer>,
) -> Result<()> {
    let program = instruction.get("program").and_then(Value::as_str);
    if !matches!(program, Some("spl-token" | "spl-token-2022")) {
        return Ok(());
    }
    let Some(parsed) = instruction.get("parsed") else {
        return Ok(());
    };
    let instruction_type = parsed.get("type").and_then(Value::as_str);
    if !matches!(instruction_type, Some("transfer" | "transferChecked")) {
        return Ok(());
    }
    let info = parsed
        .get("info")
        .filter(|value| value.is_object())
        .ok_or_else(|| anyhow::anyhow!("invalid parsed SPL transfer info"))?;
    let source = required_string(info, "source")?;
    let destination = required_string(info, "destination")?;
    let (amount, mint, decimals, mint_source, decimals_source) =
        if instruction_type == Some("transferChecked") {
            let token_amount = info
                .get("tokenAmount")
                .filter(|value| value.is_object())
                .ok_or_else(|| anyhow::anyhow!("missing checked transfer amount"))?;
            let decimals = token_amount
                .get("decimals")
                .and_then(Value::as_u64)
                .and_then(|value| u8::try_from(value).ok())
                .ok_or_else(|| anyhow::anyhow!("invalid checked transfer decimals"))?;
            (
                required_digits(token_amount, "amount")?,
                Some(required_string(info, "mint")?.to_owned()),
                Some(decimals),
                Some(TokenMetadataSource::Instruction),
                Some(TokenMetadataSource::Instruction),
            )
        } else {
            let mint = match info.get("mint") {
                None | Some(Value::Null) => None,
                Some(Value::String(mint)) if !mint.is_empty() => Some(mint.to_owned()),
                _ => anyhow::bail!("invalid SPL transfer mint"),
            };
            let mint_source = mint.as_ref().map(|_| TokenMetadataSource::Instruction);
            (
                required_digits(info, "amount")?,
                mint,
                None,
                mint_source,
                None,
            )
        };

    transfers.push(SolanaTokenTransfer {
        signature: signature.to_owned(),
        slot,
        network: network.to_owned(),
        program: program.unwrap_or_default().to_owned(),
        instruction_type: instruction_type.unwrap_or_default().to_owned(),
        source: source.to_owned(),
        destination: destination.to_owned(),
        mint,
        mint_source,
        amount,
        decimals,
        decimals_source,
        instruction_index,
        inner_instruction_index,
    });
    Ok(())
}

fn required_string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow::anyhow!("missing SPL transfer {key}"))
}

fn required_digits(value: &Value, key: &str) -> Result<String> {
    let amount = required_string(value, key)?;
    amount
        .parse::<u64>()
        .map_err(|_| anyhow::anyhow!("invalid raw SPL transfer amount"))?;
    Ok(amount.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transaction() -> Value {
        serde_json::json!({
            "slot": 42,
            "transaction": {
                "signatures": ["signature"],
                "message": {
                    "instructions": [{
                        "program": "spl-token",
                        "parsed": {
                            "type": "transferChecked",
                            "info": {
                                "source": "source-account",
                                "destination": "destination-account",
                                "mint": "mint-address",
                                "tokenAmount": {"amount": "2500000", "decimals": 6}
                            }
                        }
                    }]
                }
            },
            "meta": {"err": null, "innerInstructions": [{
                "index": 0,
                "instructions": [{
                    "program": "spl-token-2022",
                    "parsed": {
                        "type": "transfer",
                        "info": {
                            "source": "inner-source",
                            "destination": "inner-destination",
                            "amount": "7"
                        }
                    }
                }]
            }]}
        })
    }

    #[test]
    fn parses_outer_and_inner_token_transfers_without_float_conversion() {
        let transfers =
            parse_token_transfers(&transaction(), "mainnet-beta").expect("valid fixture");
        assert_eq!(transfers.len(), 2);
        assert_eq!(transfers[0].amount, "2500000");
        assert_eq!(
            transfers[0].mint_source,
            Some(TokenMetadataSource::Instruction)
        );
        assert_eq!(transfers[0].decimals, Some(6));
        assert_eq!(
            transfers[0].decimals_source,
            Some(TokenMetadataSource::Instruction)
        );
        assert_eq!(transfers[1].amount, "7");
        assert_eq!(transfers[1].mint, None);
        assert_eq!(transfers[1].mint_source, None);
        assert_eq!(transfers[1].decimals, None);
        assert_eq!(transfers[1].decimals_source, None);
        assert_eq!(transfers[1].inner_instruction_index, Some(0));
        assert_eq!(transfers[1].network, "mainnet-beta");
    }

    #[test]
    fn missing_network_identity_is_rejected() {
        assert!(parse_token_transfers(&transaction(), " ").is_err());
    }

    #[test]
    fn failed_transactions_do_not_produce_transfer_evidence() {
        let mut value = transaction();
        value["meta"]["err"] = serde_json::json!({"InstructionError": [0, "Failed"]});
        assert!(
            parse_token_transfers(&value, "mainnet-beta")
                .expect("failed tx")
                .is_empty()
        );
    }

    #[test]
    fn malformed_and_out_of_range_raw_amounts_are_rejected() {
        let mut value = transaction();
        value["transaction"]["message"]["instructions"][0]["parsed"]["info"]["tokenAmount"]["amount"] =
            serde_json::json!("1.25");
        assert!(parse_token_transfers(&value, "mainnet-beta").is_err());

        value["transaction"]["message"]["instructions"][0]["parsed"]["info"]["tokenAmount"]["amount"] =
            serde_json::json!("18446744073709551616");
        assert!(parse_token_transfers(&value, "mainnet-beta").is_err());
    }

    #[test]
    fn zero_decimal_and_maximum_raw_amount_are_preserved() {
        let mut value = transaction();
        value["transaction"]["message"]["instructions"][0]["parsed"]["info"]["tokenAmount"] =
            serde_json::json!({"amount": "18446744073709551615", "decimals": 0});

        let transfers =
            parse_token_transfers(&value, "mainnet-beta").expect("valid u64 token amount");
        assert_eq!(transfers[0].amount, "18446744073709551615");
        assert_eq!(transfers[0].decimals, Some(0));
    }

    #[test]
    fn unchecked_transfers_resolve_mint_and_decimals_from_token_balances() {
        let mut value = transaction();
        value["transaction"]["message"]["instructions"][0] = serde_json::json!({
            "program": "spl-token-2022",
            "parsed": {"type": "transfer", "info": {
                "source": "source-account",
                "destination": "destination-account",
                "amount": "123456789"
            }}
        });
        value["transaction"]["message"]["accountKeys"] = serde_json::json!([
            {"pubkey": "source-account", "signer": false, "writable": true},
            "destination-account"
        ]);
        value["meta"]["innerInstructions"] = serde_json::json!([]);
        value["meta"]["preTokenBalances"] = serde_json::json!([{
            "accountIndex": 0,
            "mint": "mint-address",
            "uiTokenAmount": {"amount": "200", "decimals": 9}
        }]);
        value["meta"]["postTokenBalances"] = serde_json::json!([{
            "accountIndex": 1,
            "mint": "mint-address",
            "uiTokenAmount": {"amount": "323456989", "decimals": 9}
        }]);

        let transfers =
            parse_token_transfers(&value, "mainnet-beta").expect("token balance metadata");
        assert_eq!(transfers.len(), 1);
        assert_eq!(transfers[0].mint.as_deref(), Some("mint-address"));
        assert_eq!(transfers[0].decimals, Some(9));
        assert_eq!(
            transfers[0].mint_source,
            Some(TokenMetadataSource::TransactionTokenBalances)
        );
        assert_eq!(
            transfers[0].decimals_source,
            Some(TokenMetadataSource::TransactionTokenBalances)
        );
        assert_eq!(transfers[0].amount, "123456789");
    }

    #[test]
    fn token_transfers_reject_conflicting_source_and_destination_metadata() {
        let mut value = transaction();
        value["transaction"]["message"]["instructions"][0] = serde_json::json!({
            "program": "spl-token",
            "parsed": {"type": "transfer", "info": {
                "source": "source-account",
                "destination": "destination-account",
                "amount": "10"
            }}
        });
        value["transaction"]["message"]["accountKeys"] =
            serde_json::json!(["source-account", "destination-account"]);
        value["meta"]["innerInstructions"] = serde_json::json!([]);
        value["meta"]["preTokenBalances"] = serde_json::json!([{
            "accountIndex": 0,
            "mint": "mint-a",
            "uiTokenAmount": {"amount": "10", "decimals": 6}
        }]);
        value["meta"]["postTokenBalances"] = serde_json::json!([{
            "accountIndex": 1,
            "mint": "mint-b",
            "uiTokenAmount": {"amount": "10", "decimals": 6}
        }]);

        assert!(parse_token_transfers(&value, "mainnet-beta").is_err());
    }

    #[test]
    fn token_balance_metadata_cannot_override_checked_instruction_metadata() {
        let mut value = transaction();
        value["transaction"]["message"]["accountKeys"] =
            serde_json::json!(["source-account", "destination-account"]);
        value["meta"]["preTokenBalances"] = serde_json::json!([{
            "accountIndex": 0,
            "mint": "different-mint",
            "uiTokenAmount": {"amount": "2500000", "decimals": 6}
        }]);
        value["meta"]["postTokenBalances"] = serde_json::json!([{
            "accountIndex": 1,
            "mint": "different-mint",
            "uiTokenAmount": {"amount": "2500000", "decimals": 6}
        }]);

        assert!(parse_token_transfers(&value, "mainnet-beta").is_err());
    }

    #[test]
    fn conflicting_pre_and_post_token_account_metadata_is_rejected() {
        let mut value = transaction();
        value["transaction"]["message"]["accountKeys"] =
            serde_json::json!(["source-account", "destination-account"]);
        value["meta"]["preTokenBalances"] = serde_json::json!([{
            "accountIndex": 0,
            "mint": "mint-a",
            "uiTokenAmount": {"amount": "10", "decimals": 6}
        }]);
        value["meta"]["postTokenBalances"] = serde_json::json!([{
            "accountIndex": 0,
            "mint": "mint-a",
            "uiTokenAmount": {"amount": "10", "decimals": 9}
        }]);

        assert!(parse_token_transfers(&value, "mainnet-beta").is_err());
    }

    #[test]
    fn conflicting_decimals_for_the_same_mint_across_accounts_are_rejected() {
        let mut value = transaction();
        value["transaction"]["message"]["instructions"][0] = serde_json::json!({
            "program": "spl-token",
            "parsed": {"type": "transfer", "info": {
                "source": "source-account",
                "destination": "destination-account",
                "amount": "10"
            }}
        });
        value["transaction"]["message"]["accountKeys"] =
            serde_json::json!(["source-account", "destination-account"]);
        value["meta"]["innerInstructions"] = serde_json::json!([]);
        value["meta"]["preTokenBalances"] = serde_json::json!([{
            "accountIndex": 0,
            "mint": "same-mint",
            "uiTokenAmount": {"amount": "10", "decimals": 6}
        }]);
        value["meta"]["postTokenBalances"] = serde_json::json!([{
            "accountIndex": 1,
            "mint": "same-mint",
            "uiTokenAmount": {"amount": "10", "decimals": 9}
        }]);

        assert!(parse_token_transfers(&value, "mainnet-beta").is_err());
    }

    #[test]
    fn unrelated_instructions_are_ignored() {
        let mut value = transaction();
        value["transaction"]["message"]["instructions"][0]["program"] = serde_json::json!("system");
        value["meta"]["innerInstructions"] = serde_json::json!([]);
        assert!(
            parse_token_transfers(&value, "mainnet-beta")
                .expect("unrelated instruction")
                .is_empty()
        );
    }
}
