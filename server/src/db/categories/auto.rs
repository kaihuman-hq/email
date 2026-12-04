//! Automatic sender category: pure, deterministic, computed on read (never stored).
//!
//! Order: known domain sets (suffix-matched, or brand + any TLD) -> free-mail (bulk = news,
//! else personal) -> local-part / domain-word hints -> bulk (`List-Unsubscribe`) = news.
//! Never yields `other`.

use super::Category::{self, *};

/// Registered domains (suffix-matched: `mail.paypal.com` matches `paypal.com`).
const DOMAINS: &[(&str, Category)] = &[
    ("csob.cz", Finance),
    ("kb.cz", Finance),
    ("fio.cz", Finance),
    ("airbank.cz", Finance),
    ("moneta.cz", Finance),
    ("rb.cz", Finance),
    ("csas.cz", Finance),
    ("mbank.cz", Finance),
    ("revolut.com", Finance),
    ("wise.com", Finance),
    ("transferwise.com", Finance),
    ("paypal.com", Finance),
    ("stripe.com", Finance),
    ("n26.com", Finance),
    ("klarna.com", Finance),
    ("coinbase.com", Finance),
    ("binance.com", Finance),
    ("degiro.com", Finance),
    ("xtb.com", Finance),
    ("trading212.com", Finance),
    ("interactivebrokers.com", Finance),
    ("visa.com", Finance),
    ("mastercard.com", Finance),
    ("americanexpress.com", Finance),
    ("commerzbank.de", Finance),
    ("sparkasse.de", Finance),
    ("deutsche-bank.de", Finance),
    ("amazon.com", Shopping),
    ("alza.cz", Shopping),
    ("rohlik.cz", Shopping),
    ("mall.cz", Shopping),
    ("datart.cz", Shopping),
    ("czc.cz", Shopping),
    ("notino.cz", Shopping),
    ("aliexpress.com", Shopping),
    ("temu.com", Shopping),
    ("etsy.com", Shopping),
    ("shopify.com", Shopping),
    ("ikea.com", Shopping),
    ("zasilkovna.cz", Shopping),
    ("packeta.com", Shopping),
    ("dpd.com", Shopping),
    ("dhl.com", Shopping),
    ("ups.com", Shopping),
    ("fedex.com", Shopping),
    ("booking.com", Travel),
    ("airbnb.com", Travel),
    ("ryanair.com", Travel),
    ("lufthansa.com", Travel),
    ("easyjet.com", Travel),
    ("wizzair.com", Travel),
    ("eurowings.com", Travel),
    ("klm.com", Travel),
    ("airfrance.com", Travel),
    ("cd.cz", Travel),
    ("regiojet.cz", Travel),
    ("regiojet.com", Travel),
    ("flixbus.com", Travel),
    ("trainline.com", Travel),
    ("bahn.de", Travel),
    ("uber.com", Travel),
    ("bolt.eu", Travel),
    ("expedia.com", Travel),
    ("kiwi.com", Travel),
    ("skyscanner.com", Travel),
    ("hotels.com", Travel),
    ("tripadvisor.com", Travel),
    ("github.com", Dev),
    ("githubusercontent.com", Dev),
    ("npmjs.com", Dev),
    ("npmjs.org", Dev),
    ("crates.io", Dev),
    ("gitlab.com", Dev),
    ("bitbucket.org", Dev),
    ("fly.io", Dev),
    ("cloudflare.com", Dev),
    ("vercel.com", Dev),
    ("netlify.com", Dev),
    ("linear.app", Dev),
    ("atlassian.com", Dev),
    ("atlassian.net", Dev),
    ("slack.com", Dev),
    ("notion.so", Dev),
    ("figma.com", Dev),
    ("sentry.io", Dev),
    ("docker.com", Dev),
    ("cloud.google.com", Dev),
    ("amazonaws.com", Dev),
    ("aws.amazon.com", Dev),
    ("digitalocean.com", Dev),
    ("hetzner.com", Dev),
    ("jetbrains.com", Dev),
    ("stackoverflow.com", Dev),
    ("openai.com", Dev),
    ("anthropic.com", Dev),
    ("zoom.us", Dev),
    ("linkedin.com", Social),
    ("facebook.com", Social),
    ("facebookmail.com", Social),
    ("x.com", Social),
    ("twitter.com", Social),
    ("instagram.com", Social),
    ("reddit.com", Social),
    ("redditmail.com", Social),
    ("discord.com", Social),
    ("meetup.com", Social),
    ("pinterest.com", Social),
    ("tiktok.com", Social),
    ("snapchat.com", Social),
    ("whatsapp.com", Social),
    ("telegram.org", Social),
    ("mastodon.social", Social),
    ("substack.com", News),
    ("mcsv.net", News),
    ("list-manage.com", News),
    ("mailchimp.com", News),
    ("beehiiv.com", News),
    ("medium.com", News),
    ("buttondown.email", News),
    ("buttondown.com", News),
    ("convertkit.com", News),
    ("sendgrid.net", News),
    ("doctolib.fr", Health),
    ("doctolib.de", Health),
    ("doctolib.com", Health),
    ("vzp.cz", Health),
    ("vozp.cz", Health),
    ("ozp.cz", Health),
    ("benu.cz", Health),
    ("drmax.cz", Health),
    ("dr.max", Health),
    ("tk.de", Health),
    ("aok.de", Health),
    ("barmer.de", Health),
    ("strava.com", Health),
    ("fitbit.com", Health),
    ("mojedatovaschranka.cz", Civic),
    ("financnisprava.cz", Civic),
    ("cssz.cz", Civic),
    ("mvcr.cz", Civic),
    ("portal.gov.cz", Civic),
    ("europa.eu", Civic),
    ("cez.cz", Civic),
    ("pre.cz", Civic),
    ("o2.cz", Civic),
    ("pplgroup.cz", Civic),
    ("bundesregierung.de", Civic),
    ("elster.de", Civic),
    ("telekom.de", Civic),
    ("swisscom.ch", Civic),
];

/// Brand names matched with any TLD (`amazon.de`, `ing.cz`, `ebay.co.uk`).
const BRANDS: &[(&str, Category)] = &[
    ("amazon", Shopping),
    ("zalando", Shopping),
    ("ebay", Shopping),
    ("ing", Finance),
    ("paypal", Finance),
    ("eon", Civic),
    ("e-on", Civic),
    ("t-mobile", Civic),
    ("vodafone", Civic),
    ("orange", Civic),
];

/// Free-mail providers (suffix-matched).
const FREE_MAIL: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "msn.com",
    "yahoo.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "seznam.cz",
    "email.cz",
    "centrum.cz",
    "atlas.cz",
    "post.cz",
    "web.de",
    "t-online.de",
];

/// Local-part / domain-word hints (whole tokens split on non-alphanumerics).
const WORDS: &[(&str, Category)] = &[
    ("invoice", Finance),
    ("invoices", Finance),
    ("billing", Finance),
    ("receipt", Finance),
    ("receipts", Finance),
    ("statement", Finance),
    ("statements", Finance),
    ("bank", Finance),
    ("banka", Finance),
    ("payment", Finance),
    ("payments", Finance),
    ("order", Shopping),
    ("orders", Shopping),
    ("shipping", Shopping),
    ("shop", Shopping),
    ("store", Shopping),
    ("eshop", Shopping),
    ("delivery", Shopping),
    ("booking", Travel),
    ("bookings", Travel),
    ("flight", Travel),
    ("flights", Travel),
    ("airline", Travel),
    ("airlines", Travel),
    ("airways", Travel),
    ("rail", Travel),
    ("hotel", Travel),
    ("hotels", Travel),
    ("reservations", Travel),
    ("ci", Dev),
    ("deploy", Dev),
    ("build", Dev),
    ("builds", Dev),
    ("pharmacy", Health),
    ("clinic", Health),
    ("doctor", Health),
    ("apotheke", Health),
    ("lekarna", Health),
    ("health", Health),
    ("gov", Civic),
    ("gouv", Civic),
    ("gob", Civic),
];

fn suffix_match(domain: &str, d: &str) -> bool {
    domain == d || domain.strip_suffix(d).is_some_and(|p| p.ends_with('.'))
}

/// Brand as the registered name: `brand.tld` or `brand.co.uk` style.
fn brand_match(labels: &[&str], brand: &str) -> bool {
    let n = labels.len();
    n >= 2
        && (labels[n - 2] == brand
            || (n >= 3
                && matches!(labels[n - 2], "co" | "com" | "org" | "ac" | "net")
                && labels[n - 3] == brand))
}

pub fn is_free_mail(domain: &str) -> bool {
    let d = domain.trim().to_ascii_lowercase();
    if FREE_MAIL.iter().any(|f| suffix_match(&d, f)) {
        return true;
    }
    let labels: Vec<&str> = d.split('.').collect();
    brand_match(&labels, "gmx")
}

fn tokens(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
}

fn word_hint<'a>(words: impl Iterator<Item = &'a str>) -> Option<Category> {
    for w in words {
        if let Some((_, c)) = WORDS.iter().find(|(k, _)| *k == w) {
            return Some(*c);
        }
    }
    None
}

/// Auto category of a sender. `bulk` = any message carries `List-Unsubscribe`.
pub fn auto(addr: &str, name: &str, bulk: bool) -> Option<Category> {
    let addr = addr.trim().to_ascii_lowercase();
    let (local, domain) = addr.rsplit_once('@')?;
    if let Some((_, c)) = DOMAINS.iter().find(|(d, _)| suffix_match(domain, d)) {
        return Some(*c);
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if is_free_mail(domain) {
        return Some(if bulk { News } else { Personal });
    }
    if let Some((_, c)) = BRANDS.iter().find(|(b, _)| brand_match(&labels, b)) {
        return Some(*c);
    }
    // Government: a `gov` label anywhere before the TLD (`portal.gov.cz`, `x.gov.uk`).
    let host = &labels[..labels.len().saturating_sub(1)];
    if host.iter().any(|l| matches!(*l, "gov" | "gouv" | "gob")) {
        return Some(Civic);
    }
    let lname = name.to_ascii_lowercase();
    let hint = word_hint(tokens(local))
        .or_else(|| word_hint(host.iter().flat_map(|l| tokens(l))))
        .or_else(|| word_hint(tokens(&lname)));
    hint.or(bulk.then_some(News))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(addr: &str) -> Option<Category> {
        auto(addr, "", false)
    }

    #[test]
    fn known_domains_suffix_match() {
        assert_eq!(a("x@mail.paypal.com"), Some(Finance));
        assert_eq!(a("x@alza.cz"), Some(Shopping));
        assert_eq!(a("noreply@github.com"), Some(Dev));
        assert_eq!(a("x@regiojet.cz"), Some(Travel));
        assert_eq!(a("x@facebookmail.com"), Some(Social));
        assert_eq!(a("x@em.substack.com"), Some(News));
        assert_eq!(a("x@mojedatovaschranka.cz"), Some(Civic));
        assert_eq!(a("x@doctolib.de"), Some(Health));
        assert_eq!(a("x@notpaypal.com"), None);
    }

    #[test]
    fn brands_any_tld() {
        assert_eq!(a("x@amazon.de"), Some(Shopping));
        assert_eq!(a("x@amazon.co.uk"), Some(Shopping));
        assert_eq!(a("x@ing.cz"), Some(Finance));
        assert_eq!(a("x@zalando.fr"), Some(Shopping));
        assert_eq!(a("x@ebay.com"), Some(Shopping));
        assert_eq!(a("x@t-mobile.cz"), Some(Civic));
        assert_eq!(a("x@vodafone.de"), Some(Civic));
        assert_eq!(a("x@eon.de"), Some(Civic));
        // Not the registered name: no match.
        assert_eq!(a("x@amazon.evil.example"), None);
    }

    #[test]
    fn free_mail_and_bulk() {
        assert_eq!(a("friend@gmail.com"), Some(Personal));
        assert_eq!(a("friend@gmx.at"), Some(Personal));
        assert_eq!(a("friend@seznam.cz"), Some(Personal));
        assert_eq!(auto("deals@gmail.com", "", true), Some(News));
        assert_eq!(auto("hi@unknown.example", "", true), Some(News));
        assert_eq!(a("hi@unknown.example"), None);
        assert!(is_free_mail("Outlook.com"));
        assert!(is_free_mail("mail.gmx.net"));
        assert!(!is_free_mail("example.com"));
    }

    #[test]
    fn word_hints() {
        assert_eq!(a("billing@acme.example"), Some(Finance));
        assert_eq!(a("no-reply+invoice@acme.example"), Some(Finance));
        assert_eq!(a("orders@acme.example"), Some(Shopping));
        assert_eq!(a("x@bookings.acme.example"), Some(Travel));
        assert_eq!(a("ci@acme.example"), Some(Dev));
        assert_eq!(a("x@portal.gov.cz"), Some(Civic));
        assert_eq!(a("x@ministry.gov.uk"), Some(Civic));
        assert_eq!(auto("x@acme.example", "City Pharmacy", false), Some(Health));
        // Domain set wins over a hint; free-mail ignores hints.
        assert_eq!(a("billing@github.com"), Some(Dev));
        assert_eq!(a("billing@gmail.com"), Some(Personal));
        assert_eq!(a("not-an-address"), None);
    }
}
