//! List-row snippet cleanup: drops separator runs (`=====`, `-----`) and
//! shortens bare URLs to their host, so the muted second line reads as text.

/// A token made only of separator characters, at least 3 long (`====`, `-*-*-`).
fn is_rule(tok: &str) -> bool {
    tok.chars().count() >= 3
        && tok.chars().all(|c| {
            matches!(
                c,
                '=' | '-' | '_' | '*' | '#' | '~' | '.' | '+' | '|' | '─' | '━' | '•'
            )
        })
}

/// `https://www.github.com/a/b?x` → `github.com/…`; other tokens unchanged.
fn short_url(tok: &str) -> Option<String> {
    let rest = tok
        .strip_prefix("https://")
        .or_else(|| tok.strip_prefix("http://"))?;
    let (host, tail) = match rest.find(['/', '?', '#']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() {
        return None;
    }
    let tail = tail.trim_end_matches(['/', ')', ']', '>', '.', ',']);
    Some(if tail.is_empty() {
        host.to_string()
    } else {
        format!("{host}/…")
    })
}

/// Cleaned snippet: no separator runs, URLs shortened, whitespace collapsed.
pub(super) fn clean(s: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for tok in s.split_whitespace() {
        if is_rule(tok) {
            continue;
        }
        let tok = tok.trim_start_matches(['<', '(', '[']);
        match short_url(tok) {
            Some(u) if out.last() != Some(&u) => out.push(u),
            Some(_) => {}
            None => out.push(tok.to_string()),
        }
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn drops_separator_runs() {
        assert_eq!(
            clean("===== ===== Hello there ----- bye"),
            "Hello there bye"
        );
        assert_eq!(clean("=========="), "");
        assert_eq!(clean("a - b ... c"), "a - b c");
    }

    #[test]
    fn shortens_urls() {
        assert_eq!(
            clean("See https://www.github.com/a/b/pull/12?x=1 now"),
            "See github.com/… now"
        );
        assert_eq!(clean("<https://example.com/>"), "example.com");
        assert_eq!(clean("https://t.co/a https://t.co/b text"), "t.co/… text");
        assert_eq!(clean("http:// alone"), "http:// alone");
    }

    #[test]
    fn keeps_plain_text() {
        assert_eq!(
            clean("  Crate of the week,\n call  "),
            "Crate of the week, call"
        );
    }
}
