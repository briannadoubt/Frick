//! Optional bounded, append-only integer ledger for a shared document.
//! The enclosing write guard compares the exact prior row at commit time.
use super::{ServerError, Value};
use crate::routes::map_get;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

const MAX_SAFE: u64 = (1 << 53) - 1;

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Movement {
    id: String,
    actor_user_id: String,
    from: Option<String>,
    to: Option<String>,
    amount: u64,
}

fn denied() -> ServerError {
    ServerError::Authorization {
        message: "Invalid shared ledger transition".into(),
        reason: Some("invalidLedger".into()),
    }
}

fn entries(doc: &Value) -> Result<Vec<Movement>, ServerError> {
    let raw = map_get(doc, "content")
        .and_then(Value::as_str)
        .ok_or_else(denied)?;
    serde_json::from_str(raw).map_err(|_| denied())
}

pub(super) fn check(
    old: Option<&Value>,
    next: &Value,
    owner: &str,
    user: &str,
) -> Result<(), ServerError> {
    let config = map_get(next, "ledgerAccounts");
    if let Some(old) = old
        && map_get(old, "ledgerAccounts") != config
    {
        return Err(denied());
    }
    let Some(config) = config else {
        return Ok(());
    };
    let keys: Vec<String> =
        serde_json::from_str(config.as_str().ok_or_else(denied)?).map_err(|_| denied())?;
    let mut balances = HashMap::new();
    if !(1..=256).contains(&keys.len())
        || keys
            .into_iter()
            .any(|k| k.is_empty() || balances.insert(k, 0u64).is_some())
    {
        return Err(denied());
    }
    let after = entries(next)?;
    let Some(old) = old else {
        return if after.is_empty() {
            Ok(())
        } else {
            Err(denied())
        };
    };
    let before = entries(old)?;
    if after == before {
        return Ok(());
    }
    if after.len() > 4096
        || after.len() != before.len() + 1
        || !after.starts_with(&before)
        || after
            .last()
            .is_none_or(|m| m.actor_user_id != user || (m.from.is_none() && user != owner))
    {
        return Err(denied());
    }
    let mut ids = HashSet::new();
    for m in after {
        if m.id.is_empty()
            || !ids.insert(m.id)
            || m.from == m.to
            || !(1..=MAX_SAFE).contains(&m.amount)
        {
            return Err(denied());
        }
        if let Some(key) = m.from {
            let balance = balances.get_mut(&key).ok_or_else(denied)?;
            *balance = balance.checked_sub(m.amount).ok_or_else(denied)?;
        }
        if let Some(key) = m.to {
            let balance = balances.get_mut(&key).ok_or_else(denied)?;
            *balance = balance
                .checked_add(m.amount)
                .filter(|n| *n <= MAX_SAFE)
                .ok_or_else(denied)?;
        }
    }
    Ok(())
}
