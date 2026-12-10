//! Gmail `X-GM-LABELS` values as decoded strings.
//!
//! imap-proto hands back quoted strings verbatim (`"\\Inbox"` → `\\Inbox`) and does
//! not decode modified UTF-7 (RFC 3501 §5.1.3). Gmail quotes system labels with an
//! escaped backslash and sends non-ASCII labels in modified UTF-7, so every label is
//! normalized here before it is compared or stored.

/// Gmail's inbox system label.
pub const INBOX: &str = "\\Inbox";

/// True for the inbox system label (case-insensitive, like IMAP flags).
pub fn is_inbox(label: &str) -> bool {
    label.eq_ignore_ascii_case(INBOX)
}

/// Unescape `\\` / `\"` and decode modified UTF-7. Idempotent for decoded labels
/// that contain neither a double backslash nor a valid `&…-` sequence.
pub fn normalize(raw: &str) -> String {
    decode_utf7(&unescape(raw))
}

/// True for a user label worth listing: not a system label (`\\Important`), not
/// INBOX, not under `[Gmail]` / `[Google Mail]`, and not a container label (`c`, `c/*`).
pub fn is_user_label(label: &str) -> bool {
    !(label.is_empty()
        || label.starts_with('\\')
        || label.eq_ignore_ascii_case("INBOX")
        || label.starts_with("[Gmail]")
        || label.starts_with("[Google Mail]")
        || label == "c"
        || label.starts_with("c/"))
}

/// True for the `Projects` parent label and every label under it (projects are listed on
/// their own page, never under Labels).
pub fn is_project(label: &str) -> bool {
    label == "Projects" || label.starts_with("Projects/")
}

/// User labels from LIST results (raw name, attributes): decoded, sorted, deduplicated.
/// `\Noselect` entries and special-use mailboxes (`\Junk`, `\Trash`, ...) are skipped.
pub fn user_labels(list: &[(String, Vec<String>)]) -> Vec<String> {
    const SKIP: [&str; 9] = [
        "\\Noselect",
        "\\All",
        "\\Archive",
        "\\Drafts",
        "\\Flagged",
        "\\Junk",
        "\\Sent",
        "\\Trash",
        "\\Important",
    ];
    let mut out: Vec<String> = list
        .iter()
        .filter(|(_, attrs)| {
            !attrs
                .iter()
                .any(|a| SKIP.iter().any(|s| s.eq_ignore_ascii_case(a)))
        })
        .map(|(name, _)| normalize(name))
        .filter(|l| is_user_label(l))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// UTF-8 → modified UTF-7 (RFC 3501 §5.1.3), the wire form of mailbox names and
/// `X-GM-LABELS` values. Inverse of the decoding in [`normalize`].
pub fn encode(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut pending: Vec<u16> = Vec::new();
    for c in label.chars() {
        if (' '..='~').contains(&c) {
            flush_utf7(&mut out, &mut pending);
            if c == '&' {
                out.push_str("&-");
            } else {
                out.push(c);
            }
        } else {
            let mut buf = [0u16; 2];
            pending.extend_from_slice(c.encode_utf16(&mut buf));
        }
    }
    flush_utf7(&mut out, &mut pending);
    out
}

fn flush_utf7(out: &mut String, units: &mut Vec<u16>) {
    if units.is_empty() {
        return;
    }
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+,";
    let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_be_bytes()).collect();
    out.push('&');
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in bytes {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 6 {
            bits -= 6;
            out.push(ALPHABET[((acc >> bits) & 63) as usize] as char);
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(ALPHABET[((acc << (6 - bits)) & 63) as usize] as char);
    }
    out.push('-');
    units.clear();
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(&n) = chars.peek()
            && (n == '\\' || n == '"')
        {
            out.push(n);
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// Modified UTF-7 → UTF-8; returns the input unchanged when it is not valid.
fn decode_utf7(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    try_decode_utf7(s).unwrap_or_else(|| s.to_string())
}

fn try_decode_utf7(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find('-')?;
        let b64 = &after[..end];
        if b64.is_empty() {
            out.push('&');
        } else {
            let units = utf16_units(&b64_decode(b64)?)?;
            out.push_str(&String::from_utf16(&units).ok()?);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn b64_value(c: u8) -> Option<u32> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b',' => 63,
        _ => return None,
    } as u32)
}

/// Unpadded base64 with `,` for `/` (modified UTF-7 alphabet).
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        acc = (acc << 6) | b64_value(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    // Padding bits must be fewer than one sextet and zero (RFC 2152).
    (bits < 6 && acc == 0 && !out.is_empty()).then_some(out)
}

fn utf16_units(bytes: &[u8]) -> Option<Vec<u16>> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    Some(pairs.iter().map(|p| u16::from_be_bytes(*p)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_gmail_labels() {
        assert_eq!(normalize(r"\\Inbox"), INBOX);
        assert_eq!(normalize(INBOX), INBOX);
        assert_eq!(normalize(r#"a\"b"#), "a\"b");
        assert_eq!(normalize("Gesch&AOQ-ft"), "Gesch\u{e4}ft");
        assert_eq!(normalize("&ZeVnLIqe-"), "\u{65e5}\u{672c}\u{8a9e}");
        assert_eq!(normalize("Tom &- Jerry"), "Tom & Jerry");
        // Not valid modified UTF-7: kept as-is.
        assert_eq!(normalize("R&D"), "R&D");
        assert_eq!(normalize("R&D-Team"), "R&D-Team");
        assert_eq!(normalize("&AOR-"), "&AOR-"); // non-zero padding bits
        assert_eq!(normalize("c/feed"), "c/feed");
        assert!(is_inbox("\\INBOX") && !is_inbox("Inbox"));
    }

    #[test]
    fn encodes_modified_utf7_roundtrip() {
        assert_eq!(encode("Gesch\u{e4}ft"), "Gesch&AOQ-ft");
        assert_eq!(encode("\u{65e5}\u{672c}\u{8a9e}"), "&ZeVnLIqe-");
        assert_eq!(encode("Tom & Jerry"), "Tom &- Jerry");
        assert_eq!(encode("plain/Work"), "plain/Work");
        for s in ["Gesch\u{e4}ft", "a\u{1f600}b", "R&D", "\u{e9}t\u{e9}", "x"] {
            assert_eq!(normalize(&encode(s)), s);
        }
    }

    #[test]
    fn filters_user_labels() {
        let e = |n: &str, a: &[&str]| (n.to_string(), a.iter().map(|s| s.to_string()).collect());
        let list = vec![
            e("INBOX", &[]),
            e("[Gmail]", &["\\Noselect"]),
            e("[Gmail]/Spam", &["\\Junk"]),
            e("[Gmail]/All Mail", &["\\All"]),
            e("c/feed", &[]),
            e("c", &[]),
            e("Work", &["\\HasNoChildren"]),
            e("Gesch&AOQ-ft", &[]),
            e("Work/Project", &[]),
            e("Junk", &["\\Junk"]),
        ];
        assert_eq!(
            user_labels(&list),
            vec!["Gesch\u{e4}ft", "Work", "Work/Project"]
        );
        assert!(!is_user_label("\\Starred") && is_user_label("Receipts"));
        assert!(
            is_project("Projects") && is_project("Projects/Acme") && is_project("Projects/A/B")
        );
        assert!(!is_project("Projectsx") && !is_project("projects/acme") && !is_project("Work"));
    }
}
