//! Signed proxy header (`X-Proxy-Sig`): the Pages Function signs each request it forwards, so
//! the proxy secret never travels on the wire and the client IP cannot be set by anyone who
//! lacks the secret. Twin of `web/src/proxy-core.ts::signHeader` (same message, same format).
//!
//! Header: `t=<unix seconds>;ip=<client ip or empty>;sig=<base64url HMAC-SHA256>`.
//! Signed message: `v1\n<t>\n<ip>\n<METHOD>\n<path?query>` under the proxy secret.
//! A header is good for [`SKEW_SECS`] either side of the server clock, for that method and path.

use std::net::IpAddr;

/// Accepted clock difference between the Pages Function and the server (seconds).
pub const SKEW_SECS: i64 = 60;

pub const HEADER: &str = "x-proxy-sig";

/// The client IP the proxy vouched for (`None`: it sent none). Inserted by `guard::proxy_secret`
/// only after a valid signature; nothing else inserts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProxyIp(pub Option<IpAddr>);

fn message(t: i64, ip: &str, method: &str, path_q: &str) -> String {
    format!("v1\n{t}\n{ip}\n{method}\n{path_q}")
}

/// Header value for one request (tests and the demo use it; production signs in the Pages Function).
pub fn sign(secret: &str, t: i64, ip: &str, method: &str, path_q: &str) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.trim().as_bytes());
    let tag = ring::hmac::sign(&key, message(t, ip, method, path_q).as_bytes());
    format!(
        "t={t};ip={ip};sig={}",
        crate::push::b64url_encode(tag.as_ref())
    )
}

/// Checks a header value; `Some(ip)` when the signature is good and fresh, else `None`.
/// An empty `ip=` is a good header without a client IP (`Some(ProxyIp(None))`).
pub fn verify(value: &str, secret: &str, method: &str, path_q: &str, now: i64) -> Option<ProxyIp> {
    let mut t = None;
    let mut ip = None;
    let mut sig = None;
    for part in value.split(';') {
        let (k, v) = part.split_once('=')?;
        let slot = match k.trim() {
            "t" => &mut t,
            "ip" => &mut ip,
            "sig" => &mut sig,
            _ => return None,
        };
        if slot.replace(v.trim()).is_some() {
            return None;
        }
    }
    let (t_raw, ip_raw, sig) = (t?, ip?, sig?);
    if t_raw.is_empty() || t_raw.len() > 12 || !t_raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let t: i64 = t_raw.parse().ok()?;
    if (now - t).abs() > SKEW_SECS {
        return None;
    }
    let parsed = if ip_raw.is_empty() {
        None
    } else {
        Some(ip_raw.parse::<IpAddr>().ok()?)
    };
    let tag = crate::push::b64url_decode(sig)?;
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.trim().as_bytes());
    // `ring::hmac::verify` compares in constant time.
    ring::hmac::verify(&key, message(t, ip_raw, method, path_q).as_bytes(), &tag).ok()?;
    Some(ProxyIp(parsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "s3cret";

    #[test]
    fn round_trip_and_ip() {
        let h = sign(S, 1000, "160.79.104.10", "POST", "/mcp");
        assert_eq!(
            verify(&h, S, "POST", "/mcp", 1000),
            Some(ProxyIp(Some("160.79.104.10".parse().unwrap())))
        );
        let none = sign(S, 1000, "", "GET", "/");
        assert_eq!(verify(&none, S, "GET", "/", 1000), Some(ProxyIp(None)));
        let v6 = sign(S, 1000, "2607:6bc0::10", "POST", "/mcp");
        assert!(verify(&v6, S, "POST", "/mcp", 1000).is_some());
    }

    #[test]
    fn known_vector_matches_the_pages_function() {
        // Same vector as `web/src/proxy-core.test.ts`.
        assert_eq!(
            sign("s3", 1_700_000_000, "1.2.3.4", "GET", "/a?b=1"),
            "t=1700000000;ip=1.2.3.4;sig=7mtexU7hG2nhfqx0qsWLcJwqI0wFlWvV-w9RqyPIPGE"
        );
    }

    #[test]
    fn refuses_tampering_staleness_and_other_requests() {
        let h = sign(S, 1000, "1.2.3.4", "POST", "/mcp");
        assert!(verify(&h, "other", "POST", "/mcp", 1000).is_none());
        assert!(verify(&h, S, "GET", "/mcp", 1000).is_none());
        assert!(verify(&h, S, "POST", "/oauth/token", 1000).is_none());
        assert!(verify(&h, S, "POST", "/mcp", 1000 + SKEW_SECS + 1).is_none());
        assert!(verify(&h, S, "POST", "/mcp", 1000 - SKEW_SECS - 1).is_none());
        assert!(verify(&h, S, "POST", "/mcp", 1000 + SKEW_SECS).is_some());
        let forged = h.replace("ip=1.2.3.4", "ip=160.79.104.10");
        assert!(verify(&forged, S, "POST", "/mcp", 1000).is_none());
        let later = h.replace("t=1000", "t=1001");
        assert!(verify(&later, S, "POST", "/mcp", 1000).is_none());
        for bad in [
            "",
            "t=1000",
            "t=1000;ip=;sig=",
            "t=x;ip=;sig=AAAA",
            "t=1000;ip=nope;sig=AAAA",
            "t=1000;t=1000;ip=;sig=AAAA",
            "t=1000;ip=;sig=AAAA;x=1",
        ] {
            assert!(verify(bad, S, "POST", "/mcp", 1000).is_none(), "{bad}");
        }
    }
}
