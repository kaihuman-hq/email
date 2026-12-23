//! Idempotency of write tools (plan D6): every write carries `idem`; the same key with the same
//! arguments gives the stored answer, with other arguments or another tool an error.

use rusqlite::Connection;
use serde_json::Value;

use crate::db::DbResult;
use crate::db::agent_data::{self, IdemRow};

/// 8 to 64 chars of `A-Za-z0-9_.:-`.
pub fn valid_key(k: &str) -> bool {
    (8..=64).contains(&k.len())
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
}

/// Object with keys sorted at every level, as text.
pub fn canonical(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .iter()
                .map(|k| format!("{}:{}", Value::String((*k).clone()), canonical(&m[*k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(a) => {
            let parts: Vec<String> = a.iter().map(canonical).collect();
            format!("[{}]", parts.join(","))
        }
        other => other.to_string(),
    }
}

pub fn args_hash(args: &Value) -> String {
    let d = ring::digest::digest(&ring::digest::SHA256, canonical(args).as_bytes());
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Seen {
    /// Nothing stored under the key.
    New,
    /// Same tool and arguments: the stored answer (JSON text).
    Replay(String),
    /// The key was used for other arguments or another tool.
    Conflict,
}

pub fn check(
    conn: &Connection,
    grant: &str,
    key: &str,
    tool: &str,
    hash: &str,
    now: i64,
) -> DbResult<Seen> {
    Ok(match agent_data::idem_get(conn, grant, key, now)? {
        None => Seen::New,
        Some(r) if r.tool == tool && r.args_hash == hash => Seen::Replay(r.result),
        Some(_) => Seen::Conflict,
    })
}

pub fn store(
    conn: &Connection,
    grant: &str,
    key: &str,
    tool: &str,
    hash: &str,
    result: &str,
    now: i64,
) -> DbResult<()> {
    let row = IdemRow {
        tool: tool.into(),
        args_hash: hash.into(),
        result: result.into(),
    };
    agent_data::idem_put(conn, grant, key, &row, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hash_ignores_key_order() {
        assert_eq!(
            args_hash(&json!({"a": 1, "b": {"x": [1, 2], "y": null}})),
            args_hash(&json!({"b": {"y": null, "x": [1, 2]}, "a": 1}))
        );
        assert_ne!(args_hash(&json!({"a": 1})), args_hash(&json!({"a": "1"})));
    }

    #[test]
    fn keys() {
        assert!(valid_key("abcdefgh") && valid_key("a-b_c.d:e12"));
        assert!(!valid_key("short") && !valid_key("has space1") && !valid_key(&"x".repeat(65)));
    }
}
