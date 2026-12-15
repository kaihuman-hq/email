//! QR code of the pairing link as inline SVG (mobile v2 WP-0): error correction level M,
//! a quiet zone of 4 modules, one `<path>` of the dark modules (one closed rectangle per
//! horizontal run), `viewBox` in modules, `fill="currentColor"` so the card's colour wins.

use maud::{Markup, html};
use qrcodegen::{QrCode, QrCodeEcc};

/// Quiet zone around the symbol, in modules (ISO/IEC 18004 asks for 4).
const QUIET: i32 = 4;

/// The `d` attribute and the side length in modules (quiet zone included).
fn path_of(text: &str) -> Option<(String, i32)> {
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let n = qr.size();
    let mut d = String::new();
    for y in 0..n {
        let mut x = 0;
        while x < n {
            if !qr.get_module(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < n && qr.get_module(x, y) {
                x += 1;
            }
            let len = x - start;
            d.push_str(&format!("M{} {}h{len}v1h-{len}z", start + QUIET, y + QUIET));
        }
    }
    Some((d, n + 2 * QUIET))
}

/// `svg` of `text` as a QR code; empty markup when the text does not fit a QR code.
pub(in crate::web) fn svg(text: &str) -> Markup {
    let Some((d, side)) = path_of(text) else {
        return html! {};
    };
    html! {
        svg.sec-qr xmlns="http://www.w3.org/2000/svg" viewBox={"0 0 " (side) " " (side)}
            width="200" height="200" role="img" aria-label="QR code of the pairing link"
            shape-rendering="crispEdges" {
            path fill="currentColor" d=(d) {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str = "kmail://pair?s=https%3A%2F%2Fmail.example&c=ABCDEFGH";

    /// Parses the `d` string back into (x, y, len) runs, checking each subpath's shape.
    fn runs(d: &str) -> Vec<(i32, i32, i32)> {
        d.split('M')
            .filter(|p| !p.is_empty())
            .map(|p| {
                assert!(p.ends_with('z'), "subpath not closed: {p}");
                let (xy, rest) = p.split_once('h').expect("h");
                let (x, y) = xy.split_once(' ').expect("x y");
                let len = rest.split_once('v').expect("v").0;
                assert_eq!(rest, format!("{len}v1h-{len}z"), "rectangle: {p}");
                (x.parse().unwrap(), y.parse().unwrap(), len.parse().unwrap())
            })
            .collect()
    }

    #[test]
    fn module_count_for_a_known_text() {
        // 53 bytes at level M need version 4 (33 modules); plus 2 * 4 quiet zone.
        let (_, side) = path_of(LINK).expect("fits");
        assert_eq!(side, 33 + 8);
        let h = svg(LINK).into_string();
        assert!(h.contains(r#"viewBox="0 0 41 41""#), "{h}");
        assert!(
            h.contains(r#"role="img""#) && h.contains("aria-label="),
            "{h}"
        );
        assert!(h.contains(r#"fill="currentColor""#), "{h}");
        assert_eq!(h.matches("<path").count(), 1, "{h}");
        assert!(h.contains(r#"class="sec-qr""#), "{h}");
    }

    #[test]
    fn quiet_zone_stays_light() {
        let (d, side) = path_of(LINK).unwrap();
        let rs = runs(&d);
        assert!(!rs.is_empty());
        for (x, y, len) in rs {
            assert!(x >= QUIET && y >= QUIET, "{x} {y}");
            assert!(x + len <= side - QUIET && y < side - QUIET, "{x} {y} {len}");
        }
        // The finder pattern's top-left corner is dark and sits right after the quiet zone.
        assert!(d.starts_with(&format!("M{QUIET} {QUIET}h7v1h-7z")), "{d}");
    }

    #[test]
    fn path_closes_and_matches_the_modules() {
        let (d, _) = path_of(LINK).unwrap();
        let qr = QrCode::encode_text(LINK, QrCodeEcc::Medium).unwrap();
        let dark: i32 = (0..qr.size())
            .flat_map(|y| (0..qr.size()).map(move |x| (x, y)))
            .filter(|&(x, y)| qr.get_module(x, y))
            .count() as i32;
        let total: i32 = runs(&d).iter().map(|r| r.2).sum();
        assert_eq!(total, dark);
    }

    #[test]
    fn deterministic() {
        assert_eq!(svg(LINK).into_string(), svg(LINK).into_string());
        assert_ne!(svg(LINK).into_string(), svg("other").into_string());
    }
}
