//! Typed UI preferences (v20 WP-E): one JSON object in `app_kv['prefs']`. Defaults fill what is
//! missing, unknown keys are ignored on read, invalid values are rejected on write.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Map, Value};

use super::DbResult;
use super::push::{kv_get, kv_set};

const KEY: &str = "prefs";

/// Allowed values per preference; the first is the default.
pub const SPEC: &[(&str, &[&str])] = &[
    ("advance", &["next", "previous", "list"]),
    ("zoom", &["auto", "1", "1.15", "1.34", "1.66"]),
    (
        "start",
        &["needs-answer", "overview", "home", "today", "zen", "sweep"],
    ),
    ("keys", &["on", "off"]),
    ("preview", &["off", "on"]),
    ("theme", &["auto", "light", "dark"]),
    ("after_send", &["done", "waiting", "stay"]),
    // Inbox zero (zero plan F4 / F7): days unread Feed / Records mail stays before it goes to
    // Done ("0" = off), and the local time of the daily Sweep nudge.
    ("feed_expire_days", &["0", "3", "7", "14", "30"]),
    ("records_expire_days", &["0", "7", "14", "30", "60", "90"]),
    (
        "sweep_at",
        &[
            "off", "06:00", "07:00", "08:00", "09:00", "10:00", "11:00", "12:00", "13:00", "14:00",
            "15:00", "16:00", "17:00", "18:00", "19:00", "20:00", "21:00", "22:00",
        ],
    ),
];

/// Bounds of `tzo` (minutes, `Date.getTimezoneOffset()`).
const TZO_MAX: i64 = 14 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Prefs {
    pub advance: String,
    pub zoom: String,
    pub start: String,
    pub keys: String,
    pub preview: String,
    pub theme: String,
    pub after_send: String,
    pub feed_expire_days: String,
    pub records_expire_days: String,
    pub sweep_at: String,
    /// Browser time zone offset in minutes (`getTimezoneOffset()`, sent by the client; 0 = UTC).
    pub tzo: i64,
    /// Key remap `{id: key}` (fix WP-4); empty = defaults.
    pub keymap: BTreeMap<String, String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self::from_map(&Map::new())
    }
}

impl Prefs {
    fn from_map(m: &Map<String, Value>) -> Self {
        let pick = |name: &str| -> String {
            let (_, allowed) = SPEC.iter().find(|(n, _)| *n == name).expect("known pref");
            m.get(name)
                .and_then(Value::as_str)
                .filter(|v| allowed.contains(v))
                .unwrap_or(allowed[0])
                .to_string()
        };
        Self {
            advance: pick("advance"),
            zoom: pick("zoom"),
            start: pick("start"),
            keys: pick("keys"),
            preview: pick("preview"),
            theme: pick("theme"),
            after_send: pick("after_send"),
            feed_expire_days: pick("feed_expire_days"),
            records_expire_days: pick("records_expire_days"),
            sweep_at: pick("sweep_at"),
            tzo: m
                .get("tzo")
                .and_then(Value::as_i64)
                .filter(|t| t.abs() <= TZO_MAX)
                .unwrap_or(0),
            keymap: m
                .get("keymap")
                .and_then(Value::as_object)
                .and_then(|o| crate::keymap::validate(o).ok())
                .unwrap_or_default(),
        }
    }
}

fn stored(c: &Connection) -> DbResult<Map<String, Value>> {
    Ok(kv_get(c, KEY)?
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default())
}

pub fn load(c: &Connection) -> DbResult<Prefs> {
    Ok(Prefs::from_map(&stored(c)?))
}

/// Validate a partial update: unknown names are ignored, a known name with a bad value is an
/// error naming it. Nothing is written on error.
pub fn validate(update: &Map<String, Value>) -> Result<Vec<(&'static str, String)>, String> {
    let mut out = Vec::new();
    for (name, allowed) in SPEC {
        let Some(v) = update.get(*name) else { continue };
        match v.as_str() {
            Some(s) if allowed.contains(&s) => out.push((*name, s.to_string())),
            _ => return Err(format!("invalid value for {name}")),
        }
    }
    if let Some(v) = update.get("keymap") {
        let o = v.as_object().ok_or("keymap must be an object")?;
        crate::keymap::validate(o)?;
    }
    if let Some(v) = update.get("tzo") {
        v.as_i64()
            .filter(|t| t.abs() <= TZO_MAX)
            .ok_or("invalid value for tzo")?;
    }
    Ok(out)
}

/// Merge `update` into the stored prefs and return the result.
pub fn update(c: &Connection, update: &Map<String, Value>) -> Result<Prefs, String> {
    let changes = validate(update)?;
    let mut m = stored(c).map_err(|e| e.to_string())?;
    for (k, v) in changes {
        m.insert(k.to_string(), Value::String(v));
    }
    if let Some(o) = update.get("keymap").and_then(Value::as_object) {
        let km = crate::keymap::validate(o)?;
        m.insert(
            "keymap".into(),
            Value::Object(km.into_iter().map(|(k, v)| (k, Value::String(v))).collect()),
        );
    }
    if let Some(t) = update.get("tzo").and_then(Value::as_i64) {
        m.insert("tzo".into(), Value::from(t));
    }
    kv_set(c, KEY, &Value::Object(m.clone()).to_string()).map_err(|e| e.to_string())?;
    Ok(Prefs::from_map(&m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use serde_json::json;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn defaults_round_trip_unknown_and_invalid() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let d = load(c)?;
            assert_eq!(
                (
                    d.advance.as_str(),
                    d.zoom.as_str(),
                    d.keys.as_str(),
                    d.start.as_str()
                ),
                ("next", "auto", "on", "needs-answer")
            );
            assert_eq!(d.after_send, "done");
            assert!(update(c, &obj(json!({"after_send": "later"}))).is_err());
            let p = update(c, &obj(json!({"zoom": "1.15", "bogus": "x"}))).unwrap();
            assert_eq!(p.zoom, "1.15");
            assert_eq!(load(c)?.zoom, "1.15");
            // Invalid value: rejected, stored value kept.
            assert!(update(c, &obj(json!({"keys": "maybe"}))).is_err());
            assert!(update(c, &obj(json!({"zoom": 2}))).is_err());
            assert_eq!(load(c)?.keys, "on");
            // Key remap: stored, replaced as a whole, rejected without a write.
            assert!(load(c)?.keymap.is_empty());
            let p = update(c, &obj(json!({"keymap": {"done": "d"}}))).unwrap();
            assert_eq!(p.keymap["done"], "d");
            assert!(update(c, &obj(json!({"keymap": {"done": "g"}}))).is_err());
            assert_eq!(load(c)?.keymap["done"], "d");
            assert!(
                update(c, &obj(json!({"keymap": {}})))
                    .unwrap()
                    .keymap
                    .is_empty()
            );
            // Junk in storage (unknown key, bad value) reads as defaults.
            kv_set(c, KEY, r#"{"zoom":"9","zzz":1,"theme":"dark"}"#)?;
            let p = load(c)?;
            assert_eq!((p.zoom.as_str(), p.theme.as_str()), ("auto", "dark"));
            Ok(())
        })
        .unwrap();
    }
}
