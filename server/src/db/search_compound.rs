//! Compound words without an extra index (fix WP-3). A long word that is two indexed words
//! (`Steuerbescheid` = `steuer` + `bescheid`, a joining `s` dropped: `Abrechnungszahlung`) is
//! split by vocabulary lookups; two adjacent query words are also tried joined
//! (`Kunden Nummer` -> `kundennummer*`, `kundensnummer*`, see `search::match_expr`).

use rusqlite::Connection;

use super::DbResult;

/// Shortest part of a split word.
const MIN_PART: usize = 4;
/// Shortest word that is split.
const MIN_WORD: usize = 8;

/// Whether a plain word may take part in a split or join: letters only, 3 or more.
pub fn joinable(word: &str) -> bool {
    word.chars().count() >= 3 && word.chars().all(char::is_alphabetic)
}

fn indexed(conn: &Connection, part: &str) -> DbResult<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM messages_fts WHERE messages_fts MATCH ?1 LIMIT 1")?
        .exists([format!("\"{part}\"")])?)
}

/// `(head, tail)` when `word` (lowercase) is two indexed words, longest head first; `None`
/// for short words, words with other characters, or no such split.
pub fn split(conn: &Connection, word: &str) -> DbResult<Option<(String, String)>> {
    let w: Vec<char> = word.to_lowercase().chars().collect();
    if w.len() < MIN_WORD || !w.iter().all(|c| c.is_alphabetic()) {
        return Ok(None);
    }
    for i in (MIN_PART..=w.len() - MIN_PART).rev() {
        let tail: String = w[i..].iter().collect();
        let mut heads = vec![w[..i].iter().collect::<String>()];
        if w[i - 1] == 's' && i > MIN_PART {
            heads.insert(0, w[..i - 1].iter().collect());
        }
        for head in heads {
            if indexed(conn, &head)? && indexed(conn, &tail)? {
                return Ok(Some((head, tail)));
            }
        }
    }
    Ok(None)
}
