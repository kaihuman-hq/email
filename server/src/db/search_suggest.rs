//! "Did you mean" for a search that found nothing (v22 WP-C stretch, migration 027). Each plain
//! word that matches no message is compared with index terms of the same first letter (porter
//! stems, from `messages_vocab`); edit distance <= 2 (<= 1 for words up to 4 letters), nearest
//! first, then the term in most messages. The stem is turned back into a word as it appears in a
//! message that contains it. Words with digits (fix WP-3) take one edit at most.

use rusqlite::{Connection, OptionalExtension};

use super::DbResult;
use super::search_query::{Cond, Query};

/// Optimal string alignment distance (insert, delete, substitute, swap neighbours).
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}

/// Distance of `word` to a stem: the word may carry a suffix (up to 3 letters) the stemmer cut off.
fn stem_distance(word: &str, stem: &str) -> usize {
    let n = word.chars().count();
    let s = stem.chars().count();
    let mut best = distance(word, stem);
    for k in s.max(n.saturating_sub(3))..n {
        let head: String = word.chars().take(k).collect();
        // Cutting more than one letter is itself a guess: it costs one edit.
        best = best.min(distance(&head, stem) + usize::from(n - k >= 2));
    }
    best
}

fn matches(conn: &Connection, word: &str) -> DbResult<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM messages_fts WHERE messages_fts MATCH ?1 LIMIT 1",
            [format!("\"{word}\"")],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Words that get a suggestion: letters (3 or more), or letters and digits mixed (`inv0ice`,
/// `order12354`; 5 or more, at least 2 letters). Pure numbers, phrases and symbols do not.
fn suggestable(w: &str) -> bool {
    let n = w.chars().count();
    let letters = w.chars().filter(|c| c.is_alphabetic()).count();
    if !w.chars().all(char::is_alphanumeric) {
        return false;
    }
    if letters == n {
        n >= 3
    } else {
        n >= 5 && letters >= 2
    }
}

/// Nearest index term for `word`, or None. A word with digits is allowed one edit only (a
/// second changed digit is another order number, not a typo).
fn nearest_stem(conn: &Connection, word: &str, cap: usize) -> DbResult<Option<String>> {
    let Some(first) = word.chars().next() else {
        return Ok(None);
    };
    let n = word.chars().count() as i64;
    let digits = word.chars().any(|c| c.is_ascii_digit());
    let max = if n <= 4 || digits { 1 } else { 2 }.min(cap);
    let next = char::from_u32(first as u32 + 1)
        .map(String::from)
        .unwrap_or_default();
    let mut st = conn.prepare_cached(
        "SELECT term, doc FROM messages_vocab WHERE term >= ?1 AND term < ?2
           AND length(term) BETWEEN ?3 AND ?4",
    )?;
    let rows = st.query_map(
        rusqlite::params![first.to_string(), next, (n - 3).max(3), n + 1],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
    )?;
    let mut best: Option<(usize, i64, String)> = None;
    for r in rows {
        let (term, doc) = r?;
        let dist = stem_distance(word, &term);
        if dist == 0 || dist > max {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(d, n, _)| (dist, -doc) < (*d, -*n))
        {
            best = Some((dist, doc, term));
        }
    }
    Ok(best.map(|(_, _, t)| t))
}

/// The word as written in a message that holds `stem` (closest to `typed`), else the stem.
fn surface(conn: &Connection, stem: &str, typed: &str) -> DbResult<String> {
    let text: Option<String> = conn
        .query_row(
            "SELECT coalesce(m.subject, '') || ' ' || substr(coalesce(m.body_text, ''), 1, 20000)
               FROM messages m WHERE m.id = (SELECT rowid FROM messages_fts
                 WHERE messages_fts MATCH ?1 LIMIT 1)",
            [format!("\"{stem}\"")],
            |r| r.get(0),
        )
        .optional()?;
    let Some(text) = text else {
        return Ok(stem.to_string());
    };
    Ok(text
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.starts_with(stem) && w.chars().count() <= stem.chars().count() + 4)
        .min_by_key(|w| distance(w, typed))
        .unwrap_or_else(|| stem.to_string()))
}

/// Pairs (typed word, suggested word) for the plain words of `q` that match nothing.
pub fn did_you_mean(conn: &Connection, q: &Query) -> DbResult<Vec<(String, String)>> {
    suggest(conn, q, 2)
}

/// fix3: like [`did_you_mean`], one edit at most (the ladder's typo step, `search::rank`).
pub fn one_edit(conn: &Connection, q: &Query) -> DbResult<Vec<(String, String)>> {
    suggest(conn, q, 1)
}

fn suggest(conn: &Connection, q: &Query, cap: usize) -> DbResult<Vec<(String, String)>> {
    let mut out = Vec::new();
    for c in q.clauses.iter().filter(|c| !c.neg) {
        let Cond::Text { text, .. } = &c.cond else {
            continue;
        };
        let w = text.to_lowercase();
        if !suggestable(&w) || matches(conn, &w)? {
            continue;
        }
        if let Some(stem) = nearest_stem(conn, &w, cap)? {
            let s = surface(conn, &stem, &w)?;
            // One edit means one edit of the word as written (not a cut-off stem suffix).
            if s != w && (cap > 1 || distance(&w, &s) <= cap) {
                out.push((text.clone(), s));
            }
        }
    }
    Ok(out)
}

/// `raw` with each typed word replaced by its suggestion (whole words, any case).
pub fn corrected(raw: &str, pairs: &[(String, String)]) -> String {
    raw.split(' ')
        .map(|tok| {
            pairs
                .iter()
                .find(|(from, _)| tok.eq_ignore_ascii_case(from))
                .map_or(tok.to_string(), |(_, to)| to.clone())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances() {
        assert_eq!(distance("invocie", "invoice"), 1);
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(stem_distance("invocie", "invoic"), 1);
        assert_eq!(stem_distance("invoice", "invoic"), 0);
    }

    #[test]
    fn digit_words_are_suggestable_when_mixed() {
        assert!(suggestable("inv0ice") && suggestable("order12354") && suggestable("abc"));
        assert!(!suggestable("12354") && !suggestable("a1b") && !suggestable("x12345"));
        assert!(!suggestable("ab") && !suggestable("foo-bar"));
    }

    #[test]
    fn corrects_whole_words() {
        let p = vec![("invocie".to_string(), "invoice".to_string())];
        assert_eq!(corrected("Invocie from:pat", &p), "invoice from:pat");
    }
}
