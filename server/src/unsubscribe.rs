//! One-click unsubscribe: `List-Unsubscribe` parsing (RFC 2369 / RFC 8058) and the guards for
//! the one request the server makes on the user's behalf.
//!
//! Stored header values are capped at 512 characters, so a long URL may be cut off; only
//! complete `<...>` entries are used.

use std::net::{IpAddr, Ipv4Addr};

use rusqlite::Connection;

use crate::config::Config;
use crate::db::DbResult;
use crate::workflow::Headers;

/// How a sender wants to be unsubscribed from, best option first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    /// RFC 8058: the server POSTs `List-Unsubscribe=One-Click` to an https URL.
    OneClick { url: String },
    /// Send a mail (RFC 6068 `mailto:` with optional `subject` and `body`).
    Mailto {
        to: String,
        subject: String,
        body: String,
    },
    /// A web page the user has to finish in the browser.
    Link { url: String },
}

/// Longest `mailto:` body that is sent.
pub const MAX_MAILTO_BODY_CHARS: usize = 200;

impl Method {
    /// What the confirm step shows: where the request goes and what it says.
    pub fn details(&self) -> serde_json::Value {
        match self {
            Method::OneClick { url } | Method::Link { url } => {
                let host = check_target(url).map(|(h, _)| h).unwrap_or_default();
                serde_json::json!({"method": self.kind(), "host": host})
            }
            Method::Mailto { to, subject, body } => serde_json::json!({
                "method": self.kind(), "to": to, "subject": subject, "body": body,
            }),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Method::OneClick { .. } => "one_click",
            Method::Mailto { .. } => "mailto",
            Method::Link { .. } => "link",
        }
    }
}

/// Complete `<...>` entries of the header value, trimmed. An entry cut off by the storage cap
/// has no closing `>` and is dropped.
fn entries(value: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = value;
    while let Some(start) = rest.find('<') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('>') else { break };
        let entry = &after[..end];
        // A second `<` before the `>` means the first entry was cut off.
        match entry.rfind('<') {
            Some(i) => out.push(entry[i + 1..].trim()),
            None => out.push(entry.trim()),
        }
        rest = &after[end + 1..];
    }
    out
}

fn is_one_click(post: Option<&str>) -> bool {
    post.is_some_and(|p| {
        p.split_whitespace()
            .collect::<String>()
            .to_ascii_lowercase()
            .contains("list-unsubscribe=one-click")
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

fn parse_mailto(entry: &str) -> Option<Method> {
    let rest = entry
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("mailto:"))?;
    let rest = &entry[rest.len()..];
    let (addr, query) = rest.split_once('?').unwrap_or((rest, ""));
    let to = percent_decode(addr.split(',').next().unwrap_or(""))
        .trim()
        .to_string();
    let valid = to.contains('@')
        && !to.starts_with('@')
        && !to.ends_with('@')
        && !to.contains(char::is_whitespace)
        && !to.contains(['<', '>', ','])
        && !has_control(&to);
    if !valid {
        return None;
    }
    let (mut subject, mut body) = (None, None);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k.to_ascii_lowercase().as_str() {
            "subject" => subject = Some(percent_decode(v)),
            "body" => body = Some(percent_decode(v)),
            _ => {}
        }
    }
    // A subject goes into a header: no line breaks.
    let subject = subject
        .map(|s| s.replace(['\r', '\n'], " "))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "unsubscribe".into());
    // The body is attacker text sent from the owner's address: cap it (and show it).
    let body: String = body
        .unwrap_or_default()
        .chars()
        .take(MAX_MAILTO_BODY_CHARS)
        .collect();
    Some(Method::Mailto { to, subject, body })
}

/// Best usable unsubscribe method: https one-click, else mailto, else a plain https link.
pub fn parse(list_unsubscribe: &str, list_unsubscribe_post: Option<&str>) -> Option<Method> {
    let entries = entries(list_unsubscribe);
    let https = entries.iter().copied().find(|e| {
        e.len() > 8
            && e.get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
            && !has_control(e)
            && !e.contains(char::is_whitespace)
    });
    if let Some(url) = https.filter(|_| is_one_click(list_unsubscribe_post)) {
        return Some(Method::OneClick { url: url.into() });
    }
    if let Some(m) = entries.iter().find_map(|e| parse_mailto(e)) {
        return Some(m);
    }
    https.map(|url| Method::Link { url: url.into() })
}

/// Method for the newest message of a thread that is not mine, if it offers one.
pub fn for_thread(conn: &Connection, cfg: &Config, gm_thrid: i64) -> DbResult<Option<Method>> {
    let mut stmt = conn.prepare_cached(
        "SELECT from_addr, headers_json FROM messages
         WHERE gm_thrid = ?1 ORDER BY received_at DESC, id DESC",
    )?;
    let rows = stmt.query_map([gm_thrid], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (from, headers) = row?;
        if cfg.is_own_address(&from) {
            continue;
        }
        let h: Headers = serde_json::from_str(&headers).unwrap_or_default();
        return Ok(h
            .get("list-unsubscribe")
            .and_then(|v| parse(v, h.get("list-unsubscribe-post").map(String::as_str))));
    }
    Ok(None)
}

// ── The one request the server makes ─────────────────────────────────────────

/// Body of the RFC 8058 request.
pub const ONE_CLICK_BODY: &str = "List-Unsubscribe=One-Click";

/// A request the server is willing to make: https, public host, fixed body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneClickRequest {
    pub url: String,
    pub host: String,
    pub port: u16,
    pub body: &'static str,
    pub content_type: &'static str,
}

/// Public (globally routable) address: not loopback, private, link-local, unspecified,
/// multicast, documentation, shared (CGNAT) or unique-local.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => public_v4(v),
        IpAddr::V6(v) => {
            if let Some(m) = v.to_ipv4_mapped() {
                return public_v4(m);
            }
            let s = v.segments();
            !(v.is_loopback()
                || (s[..6] == [0, 0, 0, 0, 0, 0]) // IPv4-compatible ::/96
                || (s[..6] == [0x64, 0xff9b, 0, 0, 0, 0]) // NAT64 64:ff9b::/96
                || s[0] == 0x2002 // 6to4
                || s[0] & 0xffc0 == 0xfec0 // site local
                || v.is_unspecified()
                || v.is_multicast()
                || s[0] & 0xfe00 == 0xfc00 // unique local
                || s[0] & 0xffc0 == 0xfe80 // link local
                || (s[0] == 0x2001 && s[1] == 0x0db8)) // documentation
        }
    }
}

fn public_v4(v: Ipv4Addr) -> bool {
    let o = v.octets();
    !(v.is_loopback()
        || v.is_private()
        || v.is_link_local()
        || v.is_unspecified()
        || v.is_broadcast()
        || v.is_multicast()
        || v.is_documentation()
        || (o[0] == 100 && (64..128).contains(&o[1])) // CGNAT
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // benchmarking 198.18.0.0/15
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protocol 192.0.0.0/24
        || o[0] == 0
        || o[0] >= 240)
}

/// Host name (lowercase, no port) and port of an https URL, or why it is refused.
/// Refuses IP literals (also odd numeric forms), `localhost`, single-label names and
/// `.local` / `.internal` / `.localhost` / `.lan` / `.home.arpa` names, and user info.
pub fn check_target(url: &str) -> Result<(String, u16), &'static str> {
    let rest = url
        .get(..8)
        .filter(|p| p.eq_ignore_ascii_case("https://"))
        .map(|_| &url[8..])
        .ok_or("only https links are used")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err("links with user info are refused");
    }
    if authority.starts_with('[') {
        return Err("IP addresses are refused");
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| "bad port")?),
        None => (authority, 443),
    };
    if port != 443 {
        return Err("only port 443 is used");
    }
    // A trailing dot (absolute name) is resolved by the HTTP client on its own: refuse.
    if host.ends_with('.') {
        return Err("bad host name");
    }
    let host = host.to_ascii_lowercase();
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return Err("bad host name");
    }
    if host.parse::<IpAddr>().is_ok() {
        return Err("IP addresses are refused");
    }
    let labels: Vec<&str> = host.split('.').collect();
    let tld = labels.last().copied().unwrap_or("");
    // 2130706433, 0x7f.1, 127.1: numeric hosts are IPs to some resolvers.
    if tld.bytes().all(|b| b.is_ascii_digit()) || tld.starts_with("0x") {
        return Err("IP addresses are refused");
    }
    if labels.len() < 2 || labels.iter().any(|l| l.is_empty()) {
        return Err("host name has no domain");
    }
    const BLOCKED: [&str; 7] = [
        "localhost",
        "local",
        "internal",
        "lan",
        "localdomain",
        "home.arpa",
        "intranet",
    ];
    if BLOCKED
        .iter()
        .any(|b| host == *b || host.ends_with(&format!(".{b}")))
    {
        return Err("internal host names are refused");
    }
    Ok((host, port))
}

/// Validate `url` and describe the request to make; nothing touches the network here.
pub fn one_click_request(url: &str) -> Result<OneClickRequest, &'static str> {
    if has_control(url) || url.contains(char::is_whitespace) {
        return Err("bad link");
    }
    let (host, port) = check_target(url)?;
    Ok(OneClickRequest {
        url: url.to_string(),
        host,
        port,
        body: ONE_CLICK_BODY,
        content_type: "application/x-www-form-urlencoded",
    })
}

/// POST the one-click request: resolve the host ourselves, refuse non-public addresses and
/// pin the connection to the vetted one (no DNS rebinding), no redirects, 10 s timeout.
/// Returns the HTTP status.
pub async fn post_one_click(req: &OneClickRequest) -> Result<u16, String> {
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((req.host.as_str(), req.port))
        .await
        .map_err(|e| format!("cannot resolve {}: {e}", req.host))?
        .collect();
    if addrs.is_empty() || addrs.iter().any(|a| !is_public_ip(a.ip())) {
        return Err("the link points to a non-public address".into());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .no_proxy() // the resolve pin means nothing through a proxy
        .resolve_to_addrs(&req.host, &addrs)
        .user_agent("email-client-unsubscribe")
        .build()
        .map_err(|e| e.to_string())?;
    let res = client
        .post(&req.url)
        .header(reqwest::header::CONTENT_TYPE, req.content_type)
        .body(req.body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    Ok(res.status().as_u16())
}

#[cfg(test)]
mod tests {
    use super::*;

    const POST: Option<&str> = Some("List-Unsubscribe=One-Click");

    fn one_click(u: &str) -> Option<Method> {
        Some(Method::OneClick { url: u.into() })
    }
    fn link(u: &str) -> Option<Method> {
        Some(Method::Link { url: u.into() })
    }

    #[test]
    fn one_click_needs_post_header_and_https() {
        let h = "<mailto:u@x.com>, <https://x.com/u?id=1>";
        assert_eq!(parse(h, POST), one_click("https://x.com/u?id=1"));
        assert_eq!(
            parse(h, Some("list-unsubscribe = one-click")),
            one_click("https://x.com/u?id=1")
        );
        // Without the Post header: mailto beats the plain link.
        assert!(matches!(parse(h, None), Some(Method::Mailto { .. })));
        assert!(matches!(
            parse(h, Some("something else")),
            Some(Method::Mailto { .. })
        ));
        // Only a link: plain link without the Post header.
        assert_eq!(parse("<https://x.com/u>", None), link("https://x.com/u"));
        // One-click claimed but only mailto offered.
        assert!(matches!(
            parse("<mailto:u@x.com>", POST),
            Some(Method::Mailto { .. })
        ));
    }

    #[test]
    fn entries_whitespace_and_order() {
        assert_eq!(
            parse("  < https://a.com/1 > ,\n\t<https://b.com/2>", POST),
            one_click("https://a.com/1")
        );
        assert_eq!(
            parse("<http://a.com/1>, <https://b.com/2>", None),
            link("https://b.com/2")
        );
        assert_eq!(parse("", POST), None);
        assert_eq!(parse("no brackets https://a.com", POST), None);
        assert_eq!(parse("<ftp://a.com/x>, <javascript:alert(1)>", POST), None);
    }

    #[test]
    fn http_is_rejected() {
        assert_eq!(parse("<http://a.com/u>", POST), None);
        assert_eq!(parse("<HTTP://a.com/u>", None), None);
        assert_eq!(parse("<HTTPS://a.com/u>", None), link("HTTPS://a.com/u"));
    }

    #[test]
    fn truncated_entry_is_ignored() {
        // Cut off at the storage cap: no closing `>`.
        assert_eq!(parse("<https://a.com/unsubscribe?token=abcdef", POST), None);
        // The complete entry before it still counts.
        assert!(matches!(
            parse(
                "<mailto:u@x.com>, <https://a.com/unsubscribe?token=abc",
                POST
            ),
            Some(Method::Mailto { .. })
        ));
        // Cut inside the second of two entries: the first complete one is used.
        assert_eq!(
            parse("<https://a.com/1>, <https://b.com/2?x=", None),
            link("https://a.com/1")
        );
        // A stray `<` before the final `>` does not glue entries together.
        assert_eq!(
            parse("<https://a.com/cut, <https://b.com/2>", None),
            link("https://b.com/2")
        );
    }

    #[test]
    fn mailto_parts_are_percent_decoded() {
        let m = parse(
            "<mailto:unsub@x.com?subject=Unsubscribe%20me%21&body=Please%0Aremove%20%C3%A9>",
            None,
        );
        assert_eq!(
            m,
            Some(Method::Mailto {
                to: "unsub@x.com".into(),
                subject: "Unsubscribe me!".into(),
                body: "Please\nremove é".into(),
            })
        );
        // Defaults, case-insensitive scheme and keys, extra params ignored, first address only.
        let m = parse("<MAILTO:a%2Bb@x.com,c@y.com?Cc=z@x.com&SUBJECT=bye>", None);
        assert_eq!(
            m,
            Some(Method::Mailto {
                to: "a+b@x.com".into(),
                subject: "bye".into(),
                body: String::new()
            })
        );
        let m = parse("<mailto:u@x.com>", None);
        assert_eq!(
            m,
            Some(Method::Mailto {
                to: "u@x.com".into(),
                subject: "unsubscribe".into(),
                body: String::new()
            })
        );
        // `+` stays a plus (RFC 6068), bad percent escapes stay as typed.
        let m = parse("<mailto:u@x.com?subject=a+b%zz>", None);
        assert_eq!(
            m,
            Some(Method::Mailto {
                to: "u@x.com".into(),
                subject: "a+b%zz".into(),
                body: String::new()
            })
        );
    }

    #[test]
    fn mailto_rejects_bad_addresses_and_header_injection() {
        assert_eq!(parse("<mailto:>", None), None);
        assert_eq!(parse("<mailto:nobody>", None), None);
        assert_eq!(parse("<mailto:a b@x.com>", None), None);
        assert_eq!(parse("<mailto:a%0Ab@x.com>", None), None);
        let m = parse("<mailto:u@x.com?subject=hi%0D%0ABcc:%20evil@x.com>", None);
        assert_eq!(
            m,
            Some(Method::Mailto {
                to: "u@x.com".into(),
                subject: "hi  Bcc: evil@x.com".into(),
                body: String::new()
            })
        );
    }

    #[test]
    fn urls_with_spaces_or_controls_are_not_links() {
        assert_eq!(parse("<https://a.com/a b>", None), None);
        assert_eq!(parse("<https://a.com/a\u{7}b>", None), None);
    }

    #[test]
    fn ssrf_guard_hosts() {
        let ok = check_target;
        assert_eq!(
            ok("https://list.example.com/u?x=1"),
            Ok(("list.example.com".into(), 443))
        );
        assert_eq!(
            ok("https://List.Example.com:443/u"),
            Ok(("list.example.com".into(), 443))
        );
        for bad in [
            "https://List.Example.com:8443/u",
            "https://example.com./u",
            "https://example.com.:443/u",
            "https://example.com../u",
            "http://example.com/u",
            "ftp://example.com/u",
            "https://127.0.0.1/u",
            "https://10.0.0.5:8080/u",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/u",
            "https://[fe80::1]/u",
            "https://[::ffff:127.0.0.1]/u",
            "https://2130706433/u",
            "https://0x7f.1/u",
            "https://127.1/u",
            "https://localhost/u",
            "https://LOCALHOST:3000/u",
            "https://foo.localhost/u",
            "https://printer.local/u",
            "https://db.internal/u",
            "https://a.b.internal./u",
            "https://intranet/u",
            "https://user@example.com/u",
            "https://user:pw@example.com/u",
            "https://example.com:notaport/u",
            "https://example.com:99999/u",
            "https:///u",
            "https://exa mple.com/u",
            "https://.example.com/u",
            "https://a..com/u",
        ] {
            assert!(check_target(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn public_ip_classification() {
        let p = |s: &str| is_public_ip(s.parse().unwrap());
        assert!(p("93.184.216.34"));
        assert!(p("2606:2800:220:1:248:1893:25c8:1946"));
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "0.0.0.0",
            "100.64.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.2.1",
            "240.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::1",
            "::7f00:1",
            "fec0::1",
            "198.18.0.1",
            "198.19.255.254",
            "192.0.0.8",
        ] {
            assert!(!p(private), "{private} should not be public");
        }
    }

    #[test]
    fn one_click_request_is_a_pure_description() {
        let r = one_click_request("https://list.example.com/u?id=1").unwrap();
        assert_eq!(r.url, "https://list.example.com/u?id=1");
        assert_eq!(r.host, "list.example.com");
        assert_eq!(r.port, 443);
        assert_eq!(r.body, "List-Unsubscribe=One-Click");
        assert_eq!(r.content_type, "application/x-www-form-urlencoded");
        assert!(one_click_request("https://127.0.0.1/u").is_err());
        assert!(one_click_request("https://a.com/u\r\nHost: evil").is_err());
    }
}
