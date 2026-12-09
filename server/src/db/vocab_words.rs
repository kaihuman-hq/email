//! Long words of the mail text, stored reversed (fix2 search, migration 032), so the words that
//! end in a query word are one index range: `nummer` finds `kundennummer`, `hausnummer`. The
//! full-text index holds porter stems and has no suffix lookup; this table holds the words as
//! written (lowercase), which `MATCH` stems like the index did. Rows are never removed: a word
//! of deleted mail only adds an alternative that matches nothing. `n` = messages that added it.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};

use super::DbResult;

/// Shortest stored word: a 4-letter tail behind a 3-letter head (`rathaus` -> `haus`).
const MIN_LEN: usize = MIN_HEAD + MIN_TAIL;
const MAX_LEN: usize = 48;
/// Distinct words taken from one message.
const MAX_PER_MESSAGE: usize = 1000;
/// Shortest query word looked up as a tail, and shortest head in front of it.
pub const MIN_TAIL: usize = 4;
const MIN_HEAD: usize = 3;
/// Range rows read per lookup (then the most frequent are kept).
const SCAN: i64 = 5000;

fn rev(w: &str) -> String {
    w.chars().rev().collect()
}

/// Distinct long letter-only words of `texts`, lowercase.
pub fn words<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in texts {
        for w in t.split(|c: char| !c.is_alphanumeric()) {
            let n = w.chars().count();
            if !(MIN_LEN..=MAX_LEN).contains(&n) || !w.chars().all(char::is_alphabetic) {
                continue;
            }
            let w = w.to_lowercase();
            if seen.insert(w.clone()) {
                out.push(w);
                if out.len() >= MAX_PER_MESSAGE {
                    return out;
                }
            }
        }
    }
    out
}

/// Record the words of one message.
pub fn add(conn: &Connection, subject: &str, body: &str) -> DbResult<()> {
    let mut st = conn.prepare_cached(
        "INSERT INTO vocab_words (rev, n) VALUES (?1, 1) ON CONFLICT(rev) DO UPDATE SET n = n + 1",
    )?;
    for w in words([subject, body]) {
        st.execute([rev(&w)])?;
    }
    Ok(())
}

fn kv(conn: &Connection, key: &str) -> DbResult<i64> {
    let v: Option<String> = conn
        .query_row("SELECT value FROM app_kv WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(v.and_then(|v| v.parse().ok()).unwrap_or(0))
}

/// Add the words of up to `batch` messages stored before migration 032; `true` when none is left.
pub fn backfill(conn: &Connection, batch: i64) -> DbResult<bool> {
    let hi = kv(conn, "vocab_words_hi")?;
    let at = kv(conn, "vocab_words_at")?;
    if at >= hi {
        return Ok(true);
    }
    let tx = conn.unchecked_transaction()?;
    let mut last = at;
    {
        let mut st = tx.prepare(
            "SELECT id, subject, body_text FROM messages WHERE id > ?1 AND id <= ?2 ORDER BY id LIMIT ?3",
        )?;
        let mut rows = st.query(params![at, hi, batch])?;
        while let Some(r) = rows.next()? {
            last = r.get(0)?;
            let s: String = r.get(1)?;
            let b: String = r.get(2)?;
            add(&tx, &s, &b)?;
        }
    }
    let done = last == at;
    let last = if done { hi } else { last };
    tx.execute(
        "INSERT OR REPLACE INTO app_kv (key, value) VALUES ('vocab_words_at', ?1)",
        [last.to_string()],
    )?;
    tx.commit()?;
    Ok(done || last >= hi)
}

/// Words that end in `word` behind a head of 3+ letters, most frequent first (at most `limit`).
/// Only the first [`SCAN`] words of the range are weighed, so for a tail shared by more words
/// the pick is the most frequent of an alphabetical (by reversed word) slice.
/// Empty for short or non-letter words.
pub fn ending_in(conn: &Connection, word: &str, limit: usize) -> DbResult<Vec<String>> {
    let w = word.to_lowercase();
    let n = w.chars().count();
    if n < MIN_TAIL || !w.chars().all(char::is_alphabetic) {
        return Ok(Vec::new());
    }
    let r = rev(&w);
    let mut st = conn.prepare_cached(
        "SELECT rev FROM (SELECT rev, n FROM vocab_words WHERE rev > ?1 AND rev < ?1 || char(1114111)
            LIMIT ?3) WHERE length(rev) >= ?2 ORDER BY n DESC, rev LIMIT ?4",
    )?;
    let out = st
        .query_map(
            params![r, (n + MIN_HEAD) as i64, SCAN, limit as i64],
            |row| row.get::<_, String>(0),
        )?
        .map(|r| r.map(|s| rev(&s)))
        .collect::<Result<_, _>>()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_long_letter_only_and_distinct() {
        let w = words([
            "Kundennummer: 12345678 kundennummer",
            "kurz Straßenbahn abc12345678 Rathaus sechs",
        ]);
        assert_eq!(w, vec!["kundennummer", "straßenbahn", "rathaus"]);
    }

    #[test]
    fn ending_in_reads_one_range() {
        let db = super::super::Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(
                c,
                "Kundennummer",
                "Hausnummer und Hausnummer, Nummernschild",
            )?;
            add(c, "", "Belegnummer Hausnummer")?;
            assert_eq!(
                ending_in(c, "Nummer", 10)?,
                vec!["hausnummer", "belegnummer", "kundennummer"]
            );
            assert_eq!(ending_in(c, "nummer", 1)?, vec!["hausnummer"]);
            assert!(ending_in(c, "mer", 10)?.is_empty(), "short tail");
            assert!(ending_in(c, "hausnummer", 10)?.is_empty(), "head too short");
            add(c, "Rathaus", "")?;
            assert_eq!(ending_in(c, "haus", 10)?, vec!["rathaus"]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn backfill_covers_messages_before_the_migration() {
        let db = super::super::Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO threads (gm_thrid, subject, snippet, last_message_at, container) VALUES (1, '', '', 0, 'done')",
                [],
            )?;
            for i in 1..=5 {
                c.execute(
                    "INSERT INTO messages (gm_msgid, gm_thrid, imap_uid, message_id_header, from_addr, from_name, to_addrs, cc_addrs, subject, body_text, received_at, labels_json, headers_json)
                     VALUES (?1, 1, ?1, ?2, 'a@b', '', '[]', '[]', 'Lieferschein', ?3, 0, '[]', '{}')",
                    params![i, format!("<{i}>"), format!("Rechnungsnummer{i} Rechnungsnummer")],
                )?;
            }
            c.execute("INSERT OR REPLACE INTO app_kv VALUES ('vocab_words_hi', '4')", [])?;
            assert!(!backfill(c, 3)?);
            assert!(backfill(c, 3)?);
            assert!(backfill(c, 3)?);
            let n: i64 = c.query_row(
                "SELECT n FROM vocab_words WHERE rev = ?1",
                [rev("rechnungsnummer")],
                |r| r.get(0),
            )?;
            assert_eq!(n, 4, "messages 1..=4");
            Ok(())
        })
        .unwrap();
    }
}
