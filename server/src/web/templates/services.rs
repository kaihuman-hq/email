//! Well-known senders: a brand tile for the avatar and a link sanity check.
//!
//! The check is a heuristic to make the reader look twice, not a verdict: mail that
//! presents itself as a known service but whose address or links point elsewhere.

/// A service recognised by sender domain or display name.
#[derive(Debug, PartialEq, Eq)]
pub struct Service {
    pub name: &'static str,
    /// Logo file name in `web/src/logos` (CSS shows it; the glyph is the fallback).
    pub slug: &'static str,
    /// One or two characters shown on the tile.
    pub glyph: &'static str,
    pub bg: &'static str,
    pub fg: &'static str,
    /// Registrable domains the service sends from and links to (subdomains match).
    pub domains: &'static [&'static str],
}

const fn svc(
    name: &'static str,
    slug: &'static str,
    glyph: &'static str,
    bg: &'static str,
    fg: &'static str,
    domains: &'static [&'static str],
) -> Service {
    Service {
        name,
        slug,
        glyph,
        bg,
        fg,
        domains,
    }
}

// Mailbox providers (gmail.com, icloud.com, outlook.com, live.com) are left out on
// purpose: anyone can send from them, so they say nothing about the service.
const SERVICES: &[Service] = &[
    svc(
        "Amazon",
        "amazon",
        "a",
        "#ff9900",
        "#111",
        &[
            "amazon.com",
            "amazon.de",
            "amazon.co.uk",
            "amazon.fr",
            "amazon.it",
            "amazon.es",
            "amazon.nl",
            "amazon.se",
            "amazon.pl",
            "amazon.ca",
            "amazon.in",
            "amazon.co.jp",
            "amazon.com.au",
            "amazon.com.br",
            "amazon.com.mx",
            "amazon.at",
            "amazon.ch",
            "amazon.be",
            "amazon.ie",
            "amazon.ae",
            "amazon.sa",
            "amazon.sg",
            "amazon.eg",
            "amazon.com.tr",
            "amazon.co.za",
            "aws.com",
            "amazonpay.com",
            "primevideo.com",
            "amzn.to",
            "amzn.com",
            "a.co",
        ],
    ),
    svc(
        "PayPal",
        "paypal",
        "P",
        "#003087",
        "#fff",
        &[
            "paypal.com",
            "paypalobjects.com",
            "paypal.de",
            "paypal.at",
            "paypal.ch",
            "paypal.fr",
            "paypal.it",
            "paypal.es",
            "paypal.nl",
            "paypal.be",
            "paypal.pl",
            "paypal.ie",
            "paypal.co.uk",
            "paypal.com.au",
            "paypal.ca",
            "paypal.in",
            "paypal.com.br",
            "paypal.com.mx",
            "paypal.co.jp",
        ],
    ),
    svc(
        "Google",
        "google",
        "G",
        "#4285f4",
        "#fff",
        &[
            "google.com",
            "youtube.com",
            "goo.gl",
            "g.co",
            "c.gle",
            "googlemail.com",
            "withgoogle.com",
            "google.de",
            "google.co.uk",
            "google.at",
            "google.ch",
        ],
    ),
    svc(
        "Apple",
        "apple",
        "A",
        "#1d1d1f",
        "#fff",
        &["apple.com", "itunes.com"],
    ),
    svc(
        "Microsoft",
        "microsoft",
        "M",
        "#0078d4",
        "#fff",
        &[
            "microsoft.com",
            "office.com",
            "microsoftonline.com",
            "azure.com",
            "aka.ms",
        ],
    ),
    svc("GitHub", "github", "gh", "#24292f", "#fff", &["github.com"]),
    svc(
        "Netflix",
        "netflix",
        "N",
        "#e50914",
        "#fff",
        &["netflix.com"],
    ),
    svc(
        "Spotify",
        "spotify",
        "S",
        "#1db954",
        "#111",
        &["spotify.com"],
    ),
    svc("Stripe", "stripe", "S", "#635bff", "#fff", &["stripe.com"]),
    svc(
        "LinkedIn",
        "linkedin",
        "in",
        "#0a66c2",
        "#fff",
        &["linkedin.com", "lnkd.in"],
    ),
    svc(
        "Facebook",
        "facebook",
        "f",
        "#1877f2",
        "#fff",
        &["facebook.com", "facebookmail.com", "fb.com", "meta.com"],
    ),
    svc(
        "eBay",
        "ebay",
        "e",
        "#e53238",
        "#fff",
        &["ebay.com", "ebay.de", "ebay.co.uk"],
    ),
    svc(
        "DHL",
        "dhl",
        "D",
        "#ffcc00",
        "#d40511",
        &["dhl.com", "dhl.de"],
    ),
    svc("UPS", "ups", "U", "#351c15", "#ffb500", &["ups.com"]),
    svc("FedEx", "fedex", "F", "#4d148c", "#fff", &["fedex.com"]),
    svc(
        "Booking.com",
        "bookingdotcom",
        "B",
        "#003580",
        "#fff",
        &["booking.com"],
    ),
    svc("Airbnb", "airbnb", "A", "#ff5a5f", "#fff", &["airbnb.com"]),
    svc("Uber", "uber", "U", "#000", "#fff", &["uber.com"]),
    svc("Slack", "slack", "S", "#4a154b", "#fff", &["slack.com"]),
    svc(
        "Dropbox",
        "dropbox",
        "D",
        "#0061ff",
        "#fff",
        &["dropbox.com"],
    ),
    svc(
        "Cloudflare",
        "cloudflare",
        "C",
        "#f38020",
        "#111",
        &["cloudflare.com"],
    ),
    // Banks: only N26 has a simple-icons mark; the rest use an empty slug (monogram tile, no mask).
    svc("N26", "n26", "N", "#36a18b", "#fff", &["n26.com"]),
    svc(
        "comdirect",
        "",
        "c",
        "#ffd500",
        "#004b5a",
        &["comdirect.de"],
    ),
    svc(
        "Trade Republic",
        "",
        "TR",
        "#111",
        "#fff",
        &["traderepublic.com"],
    ),
    svc(
        "BW-Bank",
        "",
        "BW",
        "#e2001a",
        "#fff",
        &["bw-bank.de", "lbbw.de"],
    ),
    svc(
        "ING",
        "",
        "ING",
        "#ff6200",
        "#fff",
        &["ing.de", "ing-diba.de", "ing.com"],
    ),
    svc(
        "Consorsbank",
        "",
        "C",
        "#0a8a3b",
        "#fff",
        &[
            "consorsbank.de",
            "cortalconsors.de",
            "cortal-consors.de",
            "bnpparibas.de",
        ],
    ),
];

fn host_in(host: &str, domains: &[&str]) -> bool {
    domains
        .iter()
        .any(|d| host == *d || host.strip_suffix(d).is_some_and(|rest| rest.ends_with('.')))
}

fn addr_host(addr: &str) -> String {
    addr.rsplit('@')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// Service a message is really from, by the sender's address.
pub fn by_addr(addr: &str) -> Option<&'static Service> {
    let host = addr_host(addr);
    SERVICES.iter().find(|s| host_in(&host, s.domains))
}

/// Service a display name presents itself as ("Amazon.de", "PayPal Service").
pub fn claimed(name: &str) -> Option<&'static Service> {
    let low = name.to_ascii_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    SERVICES.iter().find(|s| {
        // "Booking.com" → "booking": the first word of the service name.
        let key = s.name.to_ascii_lowercase();
        let key = key.split('.').next().unwrap_or("");
        words.contains(&key)
    })
}

/// Display name says a known service, the address is not theirs.
pub fn impostor(from_name: &str, from_addr: &str) -> Option<&'static Service> {
    let s = claimed(from_name)?;
    (!host_in(&addr_host(from_addr), s.domains)).then_some(s)
}

fn push_host(out: &mut Vec<String>, rest: &str) {
    let end = rest
        .find(|c: char| {
            matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>' | ')' | '\\') || c.is_whitespace()
        })
        .unwrap_or(rest.len());
    // `https://amazon.com@evil.example/` really goes to evil.example.
    let authority = rest[..end].rsplit('@').next().unwrap_or("");
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.contains('.') && !out.iter().any(|h| h == host) {
        out.push(host.to_string());
    }
}

/// Host part of one link value after browser-style normalisation: control characters are
/// dropped, `\\` counts as `/`, the scheme is case-insensitive, `//host` is scheme-relative.
fn link_value_host(out: &mut Vec<String>, value: &str) {
    let v: String = value
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if c == '\\' { '/' } else { c })
        .collect();
    let v = v.trim();
    let low = v.to_ascii_lowercase();
    let rest = if let Some(r) = low.strip_prefix("//") {
        &v[v.len() - r.len()..]
    } else if let Some(r) = low
        .strip_prefix("https:")
        .or_else(|| low.strip_prefix("http:"))
    {
        let t = r.trim_start_matches('/');
        // `http:host` (no slash) is a relative path, not a link to a host.
        if t.len() == r.len() {
            return;
        }
        &v[v.len() - t.len()..]
    } else {
        return;
    };
    push_host(out, rest);
}

/// Distinct link hosts of a message, sorted: `href`s of the HTML part, else URLs in the text.
pub fn link_hosts(html: Option<&str>, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let html = html.filter(|h| !h.trim().is_empty());
    match html {
        Some(h) => {
            let low = h.to_ascii_lowercase();
            let mut from = 0;
            while let Some(i) = low[from..].find("href") {
                let mut j = from + i + 4;
                from = j;
                let b = low.as_bytes();
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if b.get(j) != Some(&b'=') {
                    continue;
                }
                j += 1;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                let (start, end_pat): (usize, &[char]) = match b.get(j) {
                    Some(b'"') => (j + 1, &['"']),
                    Some(b'\'') => (j + 1, &['\'']),
                    _ => (j, &['>', ' ', '\t', '\n', '\r']),
                };
                let end = h[start..].find(end_pat).map_or(h.len(), |e| start + e);
                link_value_host(&mut out, &h[start..end]);
            }
        }
        None => {
            let t = text.replace('\\', "/");
            let low = t.to_ascii_lowercase();
            for m in ["http://", "https://"] {
                let mut rest = 0;
                while let Some(i) = low[rest..].find(m) {
                    rest += i + m.len();
                    push_host(&mut out, &t[rest..]);
                }
            }
        }
    }
    out.sort();
    out
}

/// Why a message deserves a second look.
#[derive(Debug, PartialEq, Eq)]
pub struct LinkWarning {
    pub service: &'static str,
    /// One sentence for the reader.
    pub reason: String,
    /// Where the links really go (may be empty).
    pub hosts: Vec<String>,
}

/// Check one message: sender name vs address, and whether any link goes to the service.
pub fn check(
    from_name: &str,
    from_addr: &str,
    html: Option<&str>,
    text: &str,
) -> Option<LinkWarning> {
    let hosts = link_hosts(html, text);
    if let Some(s) = impostor(from_name, from_addr) {
        return Some(LinkWarning {
            service: s.name,
            reason: format!(
                "The sender calls itself {}, but the address is {}.",
                s.name,
                from_addr.trim()
            ),
            hosts,
        });
    }
    let s = by_addr(from_addr)?;
    let foreign: Vec<String> = hosts
        .iter()
        .filter(|h| !host_in(h, s.domains))
        .cloned()
        .collect();
    if foreign.is_empty() {
        return None;
    }
    let reason = if foreign.len() == hosts.len() {
        format!(
            "This looks like {}, but none of its links go to {}.",
            s.name, s.name
        )
    } else {
        format!(
            "This looks like {}, but some links go elsewhere: {}.",
            s.name,
            foreign.join(", ")
        )
    };
    Some(LinkWarning {
        service: s.name,
        reason,
        hosts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_banks() {
        for (a, n) in [
            ("x@postbox.comdirect.de", "comdirect"),
            ("info@traderepublic.com", "Trade Republic"),
            ("a@lbbw.de", "BW-Bank"),
            ("a@mailing.ing.de", "ING"),
            ("a@cortalconsors.de", "Consorsbank"),
            ("a@n26.com", "N26"),
        ] {
            assert_eq!(by_addr(a).unwrap().name, n, "{a}");
        }
        assert!(by_addr("a@comdirect.de.evil.example").is_none());
        assert_eq!(by_addr("a@n26.com").unwrap().slug, "n26");
        assert!(by_addr("a@ing.de").unwrap().slug.is_empty());
    }

    #[test]
    fn recognises_services() {
        assert_eq!(by_addr("auto-confirm@amazon.de").unwrap().name, "Amazon");
        assert_eq!(by_addr("x@mail.paypal.com").unwrap().name, "PayPal");
        assert!(by_addr("x@notamazon.de").is_none());
        assert!(by_addr("x@amazon.de.evil.example").is_none());
        assert!(by_addr("friend@gmail.com").is_none());
        assert_eq!(claimed("Amazon.de").unwrap().name, "Amazon");
        assert_eq!(claimed("Booking Support").unwrap().name, "Booking.com");
        assert!(claimed("Amazonia Travel").is_none());
    }

    #[test]
    fn extracts_hosts() {
        let h = r#"<a href="https://www.amazon.de/x?y">a</a><img src="https://t.example/p.gif"><a href='http://Evil.example:8080/'>b</a>"#;
        assert_eq!(link_hosts(Some(h), ""), ["amazon.de", "evil.example"]);
        assert_eq!(
            link_hosts(
                None,
                "see https://amazon.com@evil.example/login and http://ok.example."
            ),
            ["evil.example", "ok.example"]
        );
        assert!(link_hosts(None, "no links, http://localhost/").is_empty());
    }

    #[test]
    fn flags_impostor_and_foreign_links() {
        let w = check(
            "Amazon",
            "security@amaz0n-verify.example",
            None,
            "http://amaz0n-verify.example/login",
        )
        .unwrap();
        assert_eq!(w.service, "Amazon");
        assert!(
            w.reason.contains("security@amaz0n-verify.example"),
            "{}",
            w.reason
        );
        assert_eq!(w.hosts, ["amaz0n-verify.example"]);

        let w = check(
            "Amazon",
            "order@amazon.com",
            None,
            "confirm at https://pay-secure.example/a",
        )
        .unwrap();
        assert!(w.reason.contains("none of its links"), "{}", w.reason);

        assert!(
            check(
                "Amazon",
                "order@amazon.com",
                None,
                "https://www.amazon.com/orders https://amazon.de/x"
            )
            .is_none()
        );
        let w = check(
            "Amazon",
            "order@amazon.com",
            None,
            "https://www.amazon.com/orders https://cdn.example/x",
        )
        .unwrap();
        assert!(w.reason.contains("cdn.example"), "{}", w.reason);
        assert!(check("Amazon", "order@amazon.com", None, "no links").is_none());
        assert!(
            check(
                "Maya",
                "maya@acme.example",
                None,
                "https://anything.example"
            )
            .is_none()
        );
    }

    #[test]
    fn brand_domain_sets_cover_legit_senders() {
        // PayPal country domains, Google's c.gle, AWS domains: never flagged.
        assert!(
            check(
                "PayPal",
                "service@paypal.de",
                None,
                "https://www.paypal.com/x"
            )
            .is_none()
        );
        assert!(
            check(
                "PayPal",
                "service@mail.paypal.ch",
                None,
                "https://paypal.at/x"
            )
            .is_none()
        );
        assert!(
            check(
                "Google Payments",
                "x@c.gle",
                None,
                "https://pay.google.com/x"
            )
            .is_none()
        );
        assert!(check("Google Cloud", "x@c.gle", None, "https://c.gle/abc").is_none());
        assert!(check("Google", "x@googlemail.com", None, "https://goo.gl/a").is_none());
        assert!(
            check(
                "Amazon Web Services",
                "no-reply@aws.com",
                None,
                "https://aws.amazon.com/x"
            )
            .is_none()
        );
        // User-content domains are not brand domains.
        assert!(by_addr("x@evil.s3.amazonaws.com").is_none());
        assert!(by_addr("x@evil.awsapps.com").is_none());
        assert!(by_addr("x@evil.github.io").is_none());
        assert!(by_addr("x@raw.githubusercontent.com").is_none());
        assert!(by_addr("x@paypal.me").is_none());
        assert!(check("Amazon", "x@amazon.at", None, "https://amazon.ch/x").is_none());
        // Real lookalikes still flagged.
        assert!(
            check(
                "PayPal",
                "service@paypal-secure.xyz",
                None,
                "https://paypal-secure.xyz/l"
            )
            .is_some()
        );
        assert!(check("PayPal", "x@paypal.de.evil.example", None, "").is_some());
        assert!(check("Amazon Web Services", "x@aws.com.evil.example", None, "").is_some());
    }

    #[test]
    fn normalises_link_forms() {
        let h = r#"<A HREF="HTTPS://Evil.example/x">a</A><a href="//evil2.example/">b</a><a href="\\evil3.example/">c</a><a href=http://evil4.example/z>d</a><a href="https:\\evil5.example">e</a><a href="/relative">f</a>"#;
        assert_eq!(
            link_hosts(Some(h), ""),
            [
                "evil.example",
                "evil2.example",
                "evil3.example",
                "evil4.example",
                "evil5.example"
            ]
        );
        assert_eq!(link_hosts(None, "go HTTPS://Up.example/a"), ["up.example"]);
        assert!(
            check(
                "Amazon",
                "o@amazon.com",
                Some(r#"<a href="//evil.example/">x</a>"#),
                ""
            )
            .is_some()
        );
    }
}
