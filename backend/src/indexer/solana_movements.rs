use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::Value;

use super::solana::parse_token_transfers;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SolanaMovementKind {
    NativeTransfer,
    TokenTransfer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SolanaMovement {
    pub signature: String,
    pub slot: u64,
    pub network: String,
    pub kind: SolanaMovementKind,
    pub program: String,
    pub source: String,
    pub destination: String,
    pub mint: Option<String>,
    pub raw_amount: String,
    pub decimals: Option<u8>,
    pub instruction_index: usize,
    pub inner_instruction_index: Option<usize>,
}

pub fn parse_movements(transaction: &Value, network: &str) -> Result<Vec<SolanaMovement>> {
    if network.trim().is_empty() {
        bail!("missing Solana network identity");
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
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow::anyhow!("missing Solana transaction signature"))?
        .to_owned();
    let slot = transaction
        .get("slot")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("missing Solana transaction slot"))?;

    let mut movements = Vec::new();
    let instructions = transaction
        .pointer("/transaction/message/instructions")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("missing Solana message instructions"))?;

    for (index, instruction) in instructions.iter().enumerate() {
        append_native_transfer(
            instruction,
            &signature,
            slot,
            network,
            index,
            None,
            &mut movements,
        )?;
    }

    if let Some(groups) = meta
        .get("innerInstructions")
        .filter(|value| !value.is_null())
    {
        let groups = groups
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("invalid Solana inner instructions"))?;
        for group in groups {
            let parent_index = group
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .ok_or_else(|| anyhow::anyhow!("invalid inner instruction parent index"))?;
            let instructions = group
                .get("instructions")
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow::anyhow!("invalid inner instruction list"))?;
            for (inner_index, instruction) in instructions.iter().enumerate() {
                append_native_transfer(
                    instruction,
                    &signature,
                    slot,
                    network,
                    parent_index,
                    Some(inner_index),
                    &mut movements,
                )?;
            }
        }
    }

    for transfer in parse_token_transfers(transaction, network)? {
        movements.push(SolanaMovement {
            signature: transfer.signature,
            slot: transfer.slot,
            network: transfer.network,
            kind: SolanaMovementKind::TokenTransfer,
            program: transfer.program,
            source: transfer.source,
            destination: transfer.destination,
            mint: transfer.mint,
            raw_amount: transfer.amount,
            decimals: transfer.decimals,
            instruction_index: transfer.instruction_index,
            inner_instruction_index: transfer.inner_instruction_index,
        });
    }

    movements.sort_by_key(|movement| {
        (movement.instruction_index, movement.inner_instruction_index)
    });
    Ok(movements)
}

fn append_native_transfer(
    instruction: &Value,
    signature: &str,
    slot: u64,
    network: &str,
    instruction_index: usize,
    inner_instruction_index: Option<usize>,
    movements: &mut Vec<SolanaMovement>,
) -> Result<()> {
    if instruction.get("program").and_then(Value::as_str) != Some("system") {
        return Ok(());
    }
    let Some(parsed) = instruction.get("parsed") else {
        return Ok(());
    };
    if parsed.get("type").and_then(Value::as_str) != Some("transfer") {
        return Ok(());
    }
    let info = parsed
        .get("info")
        .filter(|value| value.is_object())
        .ok_or_else(|| anyhow::anyhow!("invalid System Program transfer info"))?;
    let source = required_string(info, "source")?;
    let destination = required_string(info, "destination")?;
    let lamports = info
        .get("lamports")
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|raw| raw.parse::<u64>().ok()))
        })
        .ok_or_else(|| anyhow::anyhow!("invalid native transfer lamports"))?;

    movements.push(SolanaMovement {
        signature: signature.to_owned(),
        slot,
        network: network.to_owned(),
        kind: SolanaMovementKind::NativeTransfer,
        program: "system".into(),
        source: source.to_owned(),
        destination: destination.to_owned(),
        mint: None,
        raw_amount: lamports.to_string(),
        decimals: Some(9),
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
        .ok_or_else(|| anyhow::anyhow!("missing System Program transfer {key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn transaction() -> Value {
        json!({
            "slot": 42,
            "transaction": {
                "signatures": ["transaction-signature"],
                "message": {
                    "instructions": [
                        {
                            "program": "system",
                            "parsed": {
                                "type": "transfer",
                                "info": {
                                    "source": "sol-source",
                                    "destination": "sol-destination",
                                    "lamports": 2500000000_u64
                                }
                            }
                        },
                        {
                            "program": "spl-token",
                            "parsed": {
                                "type": "transferChecked",
                                "info": {
                                    "source": "token-source",
                                    "destination": "token-destination",
                                    "mint": "token-mint",
                                    "tokenAmount": {
                                        "amount": "1234567",
                                        "decimals": 6
                                    }
                                }
                            }
                        }
                    ]
                }
            },
            "meta": {
                "err": null,
                "innerInstructions": [{
                    "index": 1,
                    "instructions": [{
                        "program": "system",
                        "parsed": {
                            "type": "transfer",
                            "info": {
                                "source": "inner-source",
                                "destination": "inner-destination",
                                "lamports": 5
                            }
                        }
                    }]
                }]
            }
        })
    }

    #[test]
    fn parses_native_and_token_movements_without_float_conversion() {
        let movements = parse_movements(&transaction(), "mainnet-beta").unwrap();
        assert_eq!(movements.len(), 3);
        assert_eq!(movements[0].kind, SolanaMovementKind::NativeTransfer);
        assert_eq!(movements[0].raw_amount, "2500000000");
        assert_eq!(movements[0].decimals, Some(9));
        assert_eq!(movements[1].kind, SolanaMovementKind::TokenTransfer);
        assert_eq!(movements[1].mint.as_deref(), Some("token-mint"));
        assert_eq!(movements[1].raw_amount, "1234567");
        assert_eq!(movements[1].decimals, Some(6));
        assert_eq!(movements[2].kind, SolanaMovementKind::NativeTransfer);
        assert_eq!(movements[2].inner_instruction_index, Some(0));
        assert_eq!(movements[2].raw_amount, "5");
        assert!(movements.iter().all(|movement| {
            movement.signature == "transaction-signature"
                && movement.slot == 42
                && movement.network == "mainnet-beta"
        }));
    }

    #[test]
    fn failed_transactions_do_not_produce_movement_evidence() {
        let mut value = transaction();
        value["meta"]["err"] = json!({"InstructionError": [0, "Failed"]});
        assert!(parse_movements(&value, "mainnet-beta").unwrap().is_empty());
    }

    #[test]
    fn rejects_missing_network_and_malformed_native_amounts() {
        assert!(parse_movements(&transaction(), "").is_err());

        let mut value = transaction();
        value["transaction"]["message"]["instructions"][0]["parsed"]["info"]["lamports"] =
            json!("not-a-number");
        assert!(parse_movements(&value, "mainnet-beta").is_err());
    }
}
