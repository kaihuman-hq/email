//! Tracking pixels (HEY-style "spy pixel" defence). Works on sanitized HTML, where remote
//! images already sit in `data-src` (ammonia's normalized, double-quoted serialization).
//! `defuse` drops the `data-src` of trackers, so "Load images" never fetches them.

/// Hosts (or host suffixes) that serve open-tracking pixels.
const HOSTS: &[&str] = &[
    "list-manage.com",
    "mailchimp.com",
    "sendgrid.net",
    "mandrillapp.com",
    "mailgun.org",
    "hubspotlinks.com",
    "hubspotemail.net",
    "hs-analytics.net",
    "mktoresp.com",
    "mixmax.com",
    "mailtrack.io",
    "superhuman.com",
    "yesware.com",
    "streak.com",
    "getnotify.com",
    "bananatag.com",
    "cirrusinsight.com",
    "pardot.com",
    "exacttarget.com",
    "sparkpostmail.com",
    "customer.io",
    "intercom-mail.com",
    "convertkit-mail.com",
    "klaviyo.com",
    "mailjet.com",
    "emltrk.com",
    "open.substack.com",
];

/// Path markers of open pixels on otherwise unknown hosts.
const PATHS: &[&str] = &[
    "/open?",
    "/open.gif",
    "/o.gif",
    "/track/open",
    "/wf/open",
    "/pixel",
    "/beacon",
];

/// Host of `url` (lowercase, no port), if it is http(s).
fn host(url: &str) -> Option<String> {
    let l = url.trim().to_ascii_lowercase();
    let rest = l
        .strip_prefix("https://")
        .or_else(|| l.strip_prefix("http://"))?;
    let h = rest.split(['/', '?', '#']).next()?;
    let h = h.rsplit('@').next()?.split(':').next()?;
    (!h.is_empty()).then(|| h.to_string())
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let i = tag.find(&key)? + key.len();
    let len = tag[i..].find('"')?;
    Some(&tag[i..i + len])
}

/// Size from a `width`/`height` attribute or the same in `style`: "1", "1px", "0".
fn tiny(tag: &str, name: &str) -> bool {
    let small = |v: &str| {
        v.trim()
            .trim_end_matches("px")
            .trim()
            .parse::<f32>()
            .is_ok_and(|n| n <= 2.0)
    };
    if attr(tag, name).is_some_and(small) {
        return true;
    }
    attr(tag, "style").is_some_and(|s| {
        s.split(';').any(|d| {
            let mut kv = d.splitn(2, ':');
            kv.next()
                .is_some_and(|k| k.trim().eq_ignore_ascii_case(name))
                && kv.next().is_some_and(small)
        })
    })
}

/// Tracker host of one `<img …>` tag, if it is a tracking pixel.
fn tracker(tag: &str) -> Option<String> {
    let url = attr(tag, "data-src")?;
    let h = host(url)?;
    let known = HOSTS
        .iter()
        .any(|k| h == *k || h.ends_with(&format!(".{k}")));
    let lower = url.to_ascii_lowercase();
    let pixel =
        (tiny(tag, "width") && tiny(tag, "height")) || PATHS.iter().any(|p| lower.contains(p));
    (known || pixel).then_some(h)
}

/// Walks the `<img` tags of `html`, calling `f` with the tag and its tracker host.
fn each_img(html: &str, mut f: impl FnMut(&str, Option<String>) -> String) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find("<img") {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail.find('>').map_or(tail.len(), |e| e + 1);
        let tag = &tail[..end];
        out.push_str(&f(tag, tracker(tag)));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// Distinct tracker hosts in `html`, in order of appearance.
pub fn find(html: &str) -> Vec<String> {
    let mut hosts = Vec::new();
    each_img(html, |tag, t| {
        if let Some(h) = t
            && !hosts.contains(&h)
        {
            hosts.push(h);
        }
        tag.to_string()
    });
    hosts
}

/// `html` with the `data-src` of every tracking pixel removed (the placeholder `src` stays).
pub fn defuse(html: &str) -> String {
    each_img(html, |tag, t| match (t, attr(tag, "data-src")) {
        (Some(_), Some(v)) => tag.replacen(&format!(" data-src=\"{v}\""), "", 1),
        _ => tag.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIX: &str = r#"<p>Hi</p><img src="data:x" data-src="https://u1.list-manage.com/track/open.php?u=1" width="1" height="1">"#;

    #[test]
    fn finds_known_hosts_and_tiny_images() {
        assert_eq!(find(PIX), vec!["u1.list-manage.com"]);
        let tiny =
            r#"<img src="data:x" data-src="https://t.example/x.gif" style="width:1px;height:1px">"#;
        assert_eq!(find(tiny), vec!["t.example"]);
        let path = r#"<img src="data:x" data-src="https://mail.example/wf/open?upn=abc">"#;
        assert_eq!(find(path), vec!["mail.example"]);
    }

    #[test]
    fn ordinary_images_are_not_trackers() {
        let logo =
            r#"<img src="data:x" data-src="https://cdn.example/logo.png" width="120" height="40">"#;
        assert!(find(logo).is_empty());
        assert!(find(r#"<img src="cid:abc" width="1" height="1">"#).is_empty());
        assert_eq!(defuse(logo), logo);
    }

    #[test]
    fn defuse_drops_only_tracker_sources() {
        let html = format!(r#"{PIX}<img src="data:x" data-src="https://cdn.example/a.png">"#);
        let out = defuse(&html);
        assert!(!out.contains("list-manage"), "{out}");
        assert!(out.contains("cdn.example/a.png"), "{out}");
        assert!(find(&out).is_empty());
    }

    #[test]
    fn hosts_are_deduplicated() {
        assert_eq!(find(&format!("{PIX}{PIX}")).len(), 1);
    }
}
