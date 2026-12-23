//! Network class of a grant (plan 1.2 item 5): `anthropic` (CIDR list from config), `any`, or
//! an owner-given allow list `cidr:<a>,<b>` (personal tokens: `any` is not offered there).
//! Hand-written CIDR match on `std::net` (no `ipnet`).

use std::net::IpAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    net: IpAddr,
    bits: u8,
}

impl Cidr {
    /// `a.b.c.d/n` or `x::/n`; a bare address is a host route. None on anything else.
    pub fn parse(s: &str) -> Option<Cidr> {
        let s = s.trim();
        let (addr, bits) = match s.split_once('/') {
            Some((a, b)) => (a, Some(b)),
            None => (s, None),
        };
        let net: IpAddr = addr.parse().ok()?;
        let max = if net.is_ipv4() { 32 } else { 128 };
        let bits = match bits {
            Some(b) if !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()) && b.len() <= 3 => {
                b.parse::<u8>().ok()?
            }
            Some(_) => return None,
            None => max,
        };
        (bits <= max).then_some(Cidr { net, bits })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        // An IPv4-mapped IPv6 address is compared as IPv4.
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
            v4 => v4,
        };
        match (self.net, ip) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let m = mask32(self.bits);
                u32::from(n) & m == u32::from(a) & m
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let m = mask128(self.bits);
                u128::from(n) & m == u128::from(a) & m
            }
            _ => false,
        }
    }
}

fn mask32(bits: u8) -> u32 {
    if bits == 0 {
        0
    } else {
        u32::MAX << (32 - u32::from(bits))
    }
}

fn mask128(bits: u8) -> u128 {
    if bits == 0 {
        0
    } else {
        u128::MAX << (128 - u32::from(bits))
    }
}

pub const ANTHROPIC: &str = "anthropic";
pub const ANY: &str = "any";
/// Prefix of an allow list stored in a grant's `net`.
pub const LIST_PREFIX: &str = "cidr:";
/// Most entries in one allow list.
pub const LIST_MAX: usize = 16;
/// Narrowest allowed breadth of one entry: an IPv4 range of at least /16, IPv6 at least /32.
pub const MIN_BITS_V4: u8 = 16;
pub const MIN_BITS_V6: u8 = 32;

/// Owner text (addresses or CIDR ranges, comma / space / newline separated) as a stored
/// `cidr:` list; `Err` names the first entry that is not an address, too broad, or the count.
pub fn parse_list(input: &str) -> Result<String, String> {
    let mut out: Vec<String> = Vec::new();
    for part in input.split(|c: char| c == ',' || c.is_whitespace()) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some(c) = Cidr::parse(part) else {
            return Err(part.chars().take(64).collect());
        };
        let min = if c.net.is_ipv4() {
            MIN_BITS_V4
        } else {
            MIN_BITS_V6
        };
        if c.bits < min {
            return Err(part.chars().take(64).collect());
        }
        let norm = format!("{}/{}", c.net, c.bits);
        if !out.contains(&norm) {
            out.push(norm);
        }
    }
    if out.is_empty() || out.len() > LIST_MAX {
        return Err(String::new());
    }
    Ok(format!("{LIST_PREFIX}{}", out.join(",")))
}

/// The entries of a stored allow list (`None`: `net` is not one).
pub fn list_entries(net: &str) -> Option<Vec<&str>> {
    net.strip_prefix(LIST_PREFIX)
        .map(|l| l.split(',').filter(|e| !e.is_empty()).collect())
}

/// May a call from `ip` use a grant of network class `net`? `anthropic` needs a known IP inside
/// one of `cidrs` (an empty list refuses all); a `cidr:` list needs a known IP inside it; `any`
/// passes; an unknown class refuses.
pub fn allowed(net: &str, ip: Option<IpAddr>, cidrs: &[String]) -> bool {
    let inside = |list: &mut dyn Iterator<Item = &str>| {
        ip.is_some_and(|ip| list.filter_map(Cidr::parse).any(|c| c.contains(ip)))
    };
    if let Some(list) = list_entries(net) {
        return !list.is_empty() && inside(&mut list.into_iter());
    }
    match net {
        ANY => true,
        ANTHROPIC => inside(&mut cidrs.iter().map(String::as_str)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn parse_and_match() {
        let c = Cidr::parse("160.79.104.0/21").unwrap();
        assert!(c.contains(ip("160.79.104.1")));
        assert!(c.contains(ip("160.79.111.255")));
        assert!(!c.contains(ip("160.79.112.0")));
        assert!(c.contains(ip("::ffff:160.79.104.9")));
        let v6 = Cidr::parse("2607:6bc0::/48").unwrap();
        assert!(v6.contains(ip("2607:6bc0::10")));
        assert!(!v6.contains(ip("2607:6bc1::10")));
        assert!(!v6.contains(ip("160.79.104.1")));
        assert!(Cidr::parse("0.0.0.0/0").unwrap().contains(ip("8.8.8.8")));
        for bad in [
            "",
            "1.2.3.4/33",
            "1.2.3/24",
            "x/1",
            "1.2.3.4/",
            "1.2.3.4/+1",
            "::/129",
        ] {
            assert!(Cidr::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn classes() {
        let cidrs = vec!["10.0.0.0/8".to_string()];
        assert!(allowed(ANY, None, &[]));
        assert!(allowed(ANTHROPIC, Some(ip("10.1.2.3")), &cidrs));
        assert!(!allowed(ANTHROPIC, Some(ip("11.1.2.3")), &cidrs));
        assert!(!allowed(ANTHROPIC, None, &cidrs));
        assert!(!allowed(ANTHROPIC, Some(ip("10.1.2.3")), &[]));
        assert!(!allowed("other", Some(ip("10.1.2.3")), &cidrs));
        let list = "cidr:203.0.113.0/24,2001:db8::/48";
        assert!(allowed(list, Some(ip("203.0.113.7")), &[]));
        assert!(allowed(list, Some(ip("2001:db8::1")), &[]));
        assert!(!allowed(list, Some(ip("203.0.114.7")), &[]));
        assert!(!allowed(list, None, &[]));
        assert!(!allowed("cidr:", Some(ip("203.0.113.7")), &[]));
    }

    #[test]
    fn allow_lists() {
        assert_eq!(
            parse_list(" 203.0.113.7, 198.51.100.0/24\n2001:db8::/48 203.0.113.7 ").unwrap(),
            "cidr:203.0.113.7/32,198.51.100.0/24,2001:db8::/48"
        );
        for (bad, named) in [
            ("", ""),
            ("  ,  ", ""),
            ("0.0.0.0/0", "0.0.0.0/0"),
            ("10.0.0.0/8", "10.0.0.0/8"),
            ("::/0", "::/0"),
            ("2001::/16", "2001::/16"),
            ("203.0.113.7, nope", "nope"),
        ] {
            assert_eq!(parse_list(bad).unwrap_err(), named, "{bad}");
        }
        let many: Vec<String> = (0..=LIST_MAX).map(|i| format!("203.0.113.{i}")).collect();
        assert_eq!(parse_list(&many.join(",")).unwrap_err(), "");
        assert!(parse_list("10.1.0.0/16").is_ok());
    }
}
