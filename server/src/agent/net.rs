//! Network class of a grant (plan 1.2 item 5): `anthropic` (CIDR list from config) or `any`.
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

/// May a call from `ip` use a grant of network class `net`? `anthropic` needs a known IP inside
/// one of `cidrs` (an empty list refuses all); `any` passes; an unknown class refuses.
pub fn allowed(net: &str, ip: Option<IpAddr>, cidrs: &[String]) -> bool {
    match net {
        ANY => true,
        ANTHROPIC => ip.is_some_and(|ip| {
            cidrs
                .iter()
                .filter_map(|c| Cidr::parse(c))
                .any(|c| c.contains(ip))
        }),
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
    }
}
