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
    /// Explicit namespace (reader, categories, cal-dialog); else derived from `when` / `keys`.
    #[serde(default)]
    pub ns: Option<String>,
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

/// Namespace of a row: a remap only competes with keys of its own namespace (calendar and composer
/// keys and the second key of an `f` chord have their own handlers).
pub fn ns(r: &Row) -> &'static str {
    match r.ns.as_deref() {
        Some("reader") => return "reader",
        Some("categories") => return "categories",
        Some("sweep") => return "sweep",
        Some("cal-dialog") => return "cal-dialog",
        _ => {}
    }
    match r.when.as_str() {
        "calendar" => "calendar",
        "compose" => "compose",
        _ if r.keys.starts_with("f ") => "f",
        _ => "main",
    }
}

/// Composer and `f` keys are matched case-insensitively; they are stored lower-case.
fn fold(ns: &str, c: char) -> char {
    if matches!(ns, "compose" | "f") {
        c.to_lowercase().next().unwrap_or(c)
    } else {
        c
    }
}

/// The single character a remappable row is bound to by default: the last part of its first alternative.
fn orig(r: &Row) -> char {
    let last = r
        .keys
        .split(" / ")
        .next()
        .and_then(|a| a.rsplit(' ').next())
        .unwrap_or("");
    fold(ns(r), single(last).unwrap_or('\0'))
}

/// Validate a remap `{id: key}`: ids must be remappable rows, keys single printable characters that
/// are not a chord prefix (main and calendar) and not used by another action of the same namespace
/// (also not by two remapped ones). Composer and `f` keys are stored lower-case (letters and digits
/// only for the composer). Entries equal to the default are dropped. Nothing is applied on error.
pub fn validate(map: &Map<String, Value>) -> Result<BTreeMap<String, String>, String> {
    let table = rows();
    let mut want: BTreeMap<String, (&'static str, char, char)> = BTreeMap::new(); // id -> (ns, orig, target)
    for (id, v) in map {
        let row = table
            .iter()
            .find(|r| &r.id == id && r.remap)
            .ok_or_else(|| format!("{id} cannot be remapped"))?;
        let n = ns(row);
        let t = v
            .as_str()
            .and_then(single)
            .filter(|c| !c.is_control() && !c.is_whitespace())
            .map(|c| fold(n, c))
            .ok_or_else(|| format!("{}: use one printable character", row.label))?;
        if n == "compose" && !t.is_alphanumeric() {
            return Err(format!("{}: use a letter or digit", row.label));
        }
        if t != orig(row) {
            want.insert(id.clone(), (n, orig(row), t));
        }
    }
    // Chord prefixes: first part of every multi-part alternative that is one character.
    let mut prefixes: HashSet<char> = HashSet::new();
    // Characters taken by the keys of each namespace.
    let mut taken: HashMap<(&str, char), &str> = HashMap::new();
    for r in table {
        let n = ns(r);
        for alt in alternatives(&r.keys) {
            if alt.len() > 1
                && let Some(c) = single(&alt[0])
            {
                prefixes.insert(c);
            }
            let c = match (n, alt.as_slice()) {
                ("f", [f, k]) if f == "f" => single(k),
                ("compose", [m, s, k]) if m.starts_with("Ctrl") && s == "Shift" => single(k),
                ("compose" | "f", _) => None,
                (_, [k]) => single(k),
                (_, [s, k]) if s == "Shift" => single(k),
                _ => None,
            };
            if let Some(c) = c {
                taken.entry((n, fold(n, c))).or_insert(&r.label);
            }
        }
    }
    let vacated: HashSet<(&str, char)> = want.values().map(|(n, o, _)| (*n, *o)).collect();
    let mut used: HashMap<(&str, char), &str> = HashMap::new();
    for (id, (n, _, t)) in &want {
        let label = table.iter().find(|r| &r.id == id).map_or("", |r| &r.label);
        if !matches!(*n, "compose" | "f") && prefixes.contains(t) {
            return Err(format!(
                "'{t}' starts a shortcut sequence; pick another key"
            ));
        }
        if let Some(other) = used.insert((n, *t), label) {
            return Err(format!("'{t}' is used twice ({other} and {label})"));
        }
        // Reader keys (fold) share the screen with the main keys, so they compete with each other.
        let group: &[&str] = match *n {
            "main" | "reader" => &["main", "reader"],
            other => &[other],
        };
        // A reader key swaps within the reader (its freed key is free for the list-only main keys
        // too); a main key must be vacated in each namespace that still uses it.
        let reader_freed = *n == "reader" && vacated.contains(&("reader", *t));
        for g in group {
            if reader_freed || vacated.contains(&(*g, *t)) {
                continue;
            }
            if let Some(other) = taken.get(&(*g, *t)) {
                return Err(format!("'{t}' is already used by: {other}"));
            }
        }
    }
    Ok(want
        .into_iter()
        .map(|(id, (_, _, t))| (id, t.to_string()))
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
                    single(
                        r.keys
                            .split(" / ")
                            .next()
                            .unwrap()
                            .rsplit(' ')
                            .next()
                            .unwrap()
                    )
                    .is_some(),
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
            json!({"done": "g"}),         // chord prefix
            json!({"done": "*"}),         // chord prefix
            json!({"done": "f"}),         // chord prefix
            json!({"done": "r"}),         // taken by Reply
            json!({"done": "j"}),         // taken (next row)
            json!({"done": "D"}),         // Shift D
            json!({"done": "1"}),         // range 1…6
            json!({"nope": "d"}),         // unknown id
            json!({"calendar:Esc": "d"}), // not remappable
            json!({"done": "d", "waiting": "d"}),
        ] {
            assert!(validate(&m(bad.clone())).is_err(), "{bad}");
        }
    }

    #[test]
    fn remap_reader_categories_dialog_and_shift_g() {
        // Fold keys: swap J / K is fine; a main key is not free for them; Shift G moves in the lists.
        assert!(validate(&m(json!({"fold-next": "K", "fold-prev": "J"}))).is_ok());
        assert!(validate(&m(json!({"fold-next": "e"}))).is_err()); // Done in the reader
        assert_eq!(
            validate(&m(json!({"fold-next": "q"}))).unwrap()["fold-next"],
            "q"
        );
        assert_eq!(
            validate(&m(json!({"list:Shift G": "q"}))).unwrap()["list:Shift G"],
            "q"
        );
        assert!(validate(&m(json!({"list:Shift G": "E"}))).is_err()); // fold Shift E
        // Categories and dialog keys have their own namespace (`a` is Reply all in the lists).
        assert!(validate(&m(json!({"cat-pick": "p", "cat-next": "n"}))).is_ok());
        assert!(validate(&m(json!({"cat-pick": "j"}))).is_err()); // next sender
        assert!(validate(&m(json!({"cat-pick": "1"}))).is_err()); // category digits
        assert!(validate(&m(json!({"cal-dialog:1": "d"}))).is_err()); // don't send
        assert!(validate(&m(json!({"cal-dialog:1": "2", "cal-dialog:2": "1"}))).is_ok());
        assert!(validate(&m(json!({"cal-dialog:s": "g"}))).is_err()); // chord prefix
    }

    #[test]
    fn remap_other_namespaces() {
        // A key freed in one namespace is not free in the other (reader `o` freed, list `o` still taken).
        assert!(validate(&m(json!({"fold-open": "p", "images": "o"}))).is_err());
        // Calendar keys compete only with calendar keys (`d` is Done in the lists, Day here).
        assert_eq!(
            validate(&m(json!({"calendar:t": "x"}))).unwrap()["calendar:t"],
            "x"
        );
        assert!(validate(&m(json!({"calendar:t": "d"}))).is_err()); // Day view
        assert!(validate(&m(json!({"calendar:t": "g"}))).is_err()); // chord prefix
        assert!(validate(&m(json!({"calendar:d": "w", "calendar:w": "d"}))).is_ok());
        // `f` chords: second key; lower-cased; unique inside the chord only (`e` is Done elsewhere).
        let ok = validate(&m(json!({"filter-unread": "E"}))).unwrap();
        assert_eq!(ok["filter-unread"], "e");
        assert!(validate(&m(json!({"filter-unread": "a"}))).is_err()); // f a
        assert!(validate(&m(json!({"filter-unread": "0"}))).is_err()); // f 0
        assert!(validate(&m(json!({"filter-unread": "p", "filter-read": "p"}))).is_err());
        assert!(validate(&m(json!({"filter-unread": "r", "filter-read": "u"}))).is_ok());
        // Composer: Ctrl/⌘ Shift + letter.
        assert_eq!(
            validate(&m(json!({"compose:Ctrl/⌘ Shift D": "K"}))).unwrap()["compose:Ctrl/⌘ Shift D"],
            "k"
        );
        assert!(validate(&m(json!({"compose:Ctrl/⌘ Shift D": "l"}))).is_err());
        assert!(validate(&m(json!({"compose:Ctrl/⌘ Shift D": "#"}))).is_err());
        // The same character in two namespaces is fine.
        assert!(validate(&m(json!({"done": "`", "calendar:t": "p", "filter-unread": "p", "compose:Ctrl/⌘ Shift D": "p"}))).is_ok());
    }
}
