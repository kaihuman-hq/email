//! Compound words without an extra index (fix WP-3, fix2). A long word that is two or three
//! indexed words (`Steuerbescheid` = `steuer` + `bescheid`, `Kocherdeckelwasser`, a joining `s`
//! dropped: `Abrechnungszahlung`) is split by vocabulary lookups; adjacent query words are also
//! tried joined (`Kunden Nummer` -> `kundennummer*`, `Wasser Kocher Deckel` ->
//! `wasserkocherdeckel*`) when the index has a word starting so (see `search::match_expr_with`).

use rusqlite::Connection;

use super::DbResult;

/// Shortest part of a split word.
const MIN_PART: usize = 4;
/// Shortest word that is split.
const MIN_WORD: usize = 8;
/// Most parts of a split word.
const MAX_PARTS: usize = 3;

/// Whether a plain word may take part in a split or join: letters only, 3 or more.
pub fn joinable(word: &str) -> bool {
    word.chars().count() >= 3 && word.chars().all(char::is_alphabetic)
}

fn indexed(conn: &Connection, part: &str) -> DbResult<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM messages_fts WHERE messages_fts MATCH ?1 LIMIT 1")?
        .exists([format!("\"{part}\"")])?)
}

/// Whether some indexed word starts with `prefix` (a join worth trying).
pub fn prefix_indexed(conn: &Connection, prefix: &str) -> DbResult<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM messages_fts WHERE messages_fts MATCH ?1 LIMIT 1")?
        .exists([format!("\"{prefix}\"*")])?)
}

/// Parts of `w` (2 to `parts_left`), each indexed, longest head first.
fn split_chars(conn: &Connection, w: &[char], parts_left: usize) -> DbResult<Option<Vec<String>>> {
    if w.len() < MIN_WORD {
        return Ok(None);
    }
    // Two parts first (all heads), then a head with a split tail.
    for deep in [false, true] {
        if deep && parts_left < 3 {
            break;
        }
        for i in (MIN_PART..=w.len() - MIN_PART).rev() {
            let tail = &w[i..];
            let mut heads = vec![w[..i].iter().collect::<String>()];
            if w[i - 1] == 's' && i > MIN_PART {
                heads.insert(0, w[..i - 1].iter().collect());
            }
            for head in heads {
                if !indexed(conn, &head)? {
                    continue;
                }
                if !deep {
                    let t: String = tail.iter().collect();
                    if indexed(conn, &t)? {
                        return Ok(Some(vec![head, t]));
                    }
                } else if let Some(rest) = split_chars(conn, tail, parts_left - 1)? {
                    let mut v = vec![head];
                    v.extend(rest);
                    return Ok(Some(v));
                }
            }
        }
    }
    Ok(None)
}

/// The parts (2 or 3) when `word` (any case) is made of indexed words; `None` for short words,
/// words with other characters, or no such split.
pub fn split(conn: &Connection, word: &str) -> DbResult<Option<Vec<String>>> {
    let w: Vec<char> = word.to_lowercase().chars().collect();
    if !w.iter().all(|c| c.is_alphabetic()) {
        return Ok(None);
    }
    split_chars(conn, &w, MAX_PARTS)
}

/// Spellings of the joined `words` (2 or 3): plain and with a joining `s` after each word but
/// the last (`kunden` + `nummer` -> `kundennummer`, `kundensnummer`).
pub fn join_variants(words: &[&str]) -> Vec<String> {
    let mut out = vec![String::new()];
    for (i, w) in words.iter().enumerate() {
        let last = i + 1 == words.len();
        out = out
            .into_iter()
            .flat_map(|p| {
                let mut v = vec![format!("{p}{w}")];
                if !last {
                    v.push(format!("{p}{w}s"));
                }
                v
            })
            .collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::join_variants;

    #[test]
    fn variants_add_a_joining_s() {
        assert_eq!(
            join_variants(&["kunden", "nummer"]),
            ["kundennummer", "kundensnummer"]
        );
        assert_eq!(
            join_variants(&["a", "b", "c"]),
            ["abc", "absc", "asbc", "asbsc"]
        );
    }
}
