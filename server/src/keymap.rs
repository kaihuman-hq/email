//! The shared key table (`web/src/keymap.json`, also the browser's `keymap.ts`) and the validation of
//! a user's key remap (pref `keymap`, fix WP-4). Embedded with `include_str!` (a source file, so it
//! works without `web/dist`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Debug, Clone, Deserialize)]
pub struct Row {
    pub id: String,
    pub keys: String,
    pub label: String,
    pub group: String,
    pub when: String,
    #[serde(default)]
    pub remap: bool,
}

const TABLE: &str = include_str!("../../web/src/keymap.json");

/// The table, parsed once.
pub fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| serde_json::from_str(TABLE).expect("web/src/keymap.json is valid"))
}

/// Alternatives of a `keys` string (separated by " / "), ranges (`1…6`) expanded; each is a chord.
pub fn alternatives(keys: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for alt in keys.split(" / ") {
        let c: Vec<char> = alt.chars().collect();
        if c.len() == 3 && c[1] == '…' {
            for x in c[0]..=c[2] {
                out.push(vec![x.to_string()]);
            }
        } else {
            out.push(alt.split(' ').map(str::to_string).collect());
        }
    }
    out
}

fn single(s: &str) -> Option<char> {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// The single character a remappable row is bound to by default.
fn orig(r: &Row) -> char {
    single(r.keys.split(" / ").next().unwrap_or("")).unwrap_or('\0')
}

/// Validate a remap `{id: key}`: ids must be remappable rows, keys single printable characters that
/// are not a chord prefix and not used by another action (also not by two remapped ones). Entries
/// equal to the default are dropped. Nothing is applied on error.
pub fn validate(map: &Map<String, Value>) -> Result<BTreeMap<String, String>, String> {
    let table = rows();
    let mut want: BTreeMap<String, (char, char)> = BTreeMap::new(); // id -> (orig, target)
    for (id, v) in map {
        let row = table
            .iter()
            .find(|r| &r.id == id && r.remap)
            .ok_or_else(|| format!("{id} cannot be remapped"))?;
        let t = v
            .as_str()
            .and_then(single)
            .filter(|c| !c.is_control() && !c.is_whitespace())
            .ok_or_else(|| format!("{}: use one printable character", row.label))?;
        if t != orig(row) {
            want.insert(id.clone(), (orig(row), t));
        }
    }
    // Chord prefixes: first part of every multi-part alternative that is one character.
    let mut prefixes: HashSet<char> = HashSet::new();
    // Characters taken by the keys that act in the lists, reader and Screener (calendar and
    // composer keys are handled by their own listeners, where the remap does not apply).
    let mut taken: HashMap<char, &str> = HashMap::new();
    for r in table {
        for alt in alternatives(&r.keys) {
            if alt.len() > 1
                && let Some(c) = single(&alt[0])
            {
                prefixes.insert(c);
            }
            if matches!(r.when.as_str(), "calendar" | "compose") {
                continue;
            }
            let c = match alt.as_slice() {
                [k] => single(k),
                [s, k] if s == "Shift" => single(k),
                _ => None,
            };
            if let Some(c) = c {
                taken.entry(c).or_insert(&r.label);
            }
        }
    }
    let vacated: HashSet<char> = want.values().map(|(o, _)| *o).collect();
    let mut used: HashMap<char, &str> = HashMap::new();
    for (id, (_, t)) in &want {
        let label = table.iter().find(|r| &r.id == id).map_or("", |r| &r.label);
        if prefixes.contains(t) {
            return Err(format!(
                "'{t}' starts a shortcut sequence; pick another key"
            ));
        }
        if let Some(other) = used.insert(*t, label) {
            return Err(format!("'{t}' is used twice ({other} and {label})"));
        }
        if !vacated.contains(t)
            && let Some(other) = taken.get(t)
        {
            return Err(format!("'{t}' is already used by: {other}"));
        }
    }
    Ok(want
        .into_iter()
        .map(|(id, (_, t))| (id, t.to_string()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn m(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn table_has_unique_ids_and_remappable_rows() {
        let mut ids = HashSet::new();
        for r in rows() {
            assert!(ids.insert(r.id.as_str()), "duplicate id {}", r.id);
            if r.remap {
                assert!(
                    single(r.keys.split(" / ").next().unwrap()).is_some(),
                    "{}",
                    r.id
                );
            }
        }
        assert!(rows().iter().any(|r| r.id == "done" && r.remap));
    }

    #[test]
    fn remap_rules() {
        // A free key works; the default is dropped.
        assert_eq!(validate(&m(json!({"done": "d"}))).unwrap()["done"], "d");
        assert!(validate(&m(json!({"done": "e"}))).unwrap().is_empty());
        // Swapping two actions is fine (both originals are freed).
        assert!(validate(&m(json!({"done": "w", "waiting": "e"}))).is_ok());
        for bad in [
            json!({"done": "ab"}),
            json!({"done": ""}),
            json!({"done": " "}),
            json!({"done": 5}),
            json!({"done": "g"}),       // chord prefix
            json!({"done": "*"}),       // chord prefix
            json!({"done": "f"}),       // chord prefix
            json!({"done": "r"}),       // taken by Reply
            json!({"done": "j"}),       // taken (next row)
            json!({"done": "D"}),       // Shift D
            json!({"done": "1"}),       // range 1…6
            json!({"nope": "d"}),       // unknown id
            json!({"calendar:t": "d"}), // not remappable
            json!({"done": "d", "waiting": "d"}),
        ] {
            assert!(validate(&m(bad.clone())).is_err(), "{bad}");
        }
    }
}
