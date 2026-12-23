//! Withheld mail (plan D10): the agent gets metadata and `withheld: <reason>`, never the text.
//!
//! `security`: reset, verification, sign-in, code and 2FA words (EN + DE) in subject or sender,
//! or a machine mail with a one-time code in the first 500 chars. `screener`: the owner has not
//! decided on the sender. Heuristic: a miss is a documented residual risk.

use super::shape;
use std::sync::LazyLock;

/// Lower-cased substrings of the subject.
const SUBJECT: [&str; 52] = [
    "password",
    "passcode",
    "verification",
    "verify",
    "sign-in",
    "sign in",
    "signin",
    "log in",
    "log-in",
    "login",
    "security code",
    "security alert",
    "one-time",
    "one time",
    "2fa",
    "two-factor",
    "two factor",
    "2-step",
    "two-step",
    "authentication",
    "confirmation code",
    "magic link",
    "new device",
    "confirm your email",
    "confirm your e-mail",
    "reset",
    "access code",
    "recovery code",
    "passkey",
    "passwort",
    "kennwort",
    "zurücksetzen",
    "bestätigungscode",
    "verifizierung",
    "verifizieren",
    "sicherheitscode",
    "sicherheitswarnung",
    "sicherheitshinweis",
    "anmeldung",
    "anmelde",
    "einmalcode",
    "einmalpasswort",
    "zwei-faktor",
    "zweifaktor",
    "2-faktor",
    "e-mail-adresse",
    "neues gerät",
    "neuen gerät",
    "zugangsdaten",
    "zugangscode",
    "freigabecode",
    "geheimzahl",
];

/// Whole words of the subject.
const SUBJECT_WORDS: [&str; 4] = ["otp", "pin", "tan", "mfa"];

/// Substrings of the sender address.
const SENDER: [&str; 13] = [
    "security",
    "verify",
    "verification",
    "login",
    "signin",
    "otp",
    "2fa",
    "password",
    "passwort",
    "accounts.google.com",
    "id.apple.com",
    "accountprotection.microsoft.com",
    "auth",
];

/// Local parts that mark machine mail.
const MACHINE: [&str; 17] = [
    "team",
    "hello",
    "support",
    "noreply",
    "no-reply",
    "no_reply",
    "donotreply",
    "do-not-reply",
    "notification",
    "notify",
    "alert",
    "service",
    "mailer",
    "info",
    "account",
    "auto",
    "system",
];

/// Words that make a number a code when they stand shortly before it.
const CODE_WORDS: [&str; 10] = [
    "code",
    "pin",
    "tan",
    "otp",
    "passcode",
    "passwort",
    "kennwort",
    "password",
    "token",
    "geheimzahl",
];

/// Words that make a number a reference (order, customer, ...) rather than a code.
const REF_WORDS: [&str; 29] = [
    "order", "bestell", "invoice", "rechnung", "nummer", "number", "nr", "no", "kunden",
    "customer", "account", "konto", "tracking", "sendung", "ref", "ticket", "case", "id",
    "booking", "buchung", "vertrag", "contract", "artikel", "item", "tel", "phone", "fon", "fax",
    "mobil",
];

static NUM: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"\d{3,4}[ -]\d{3,4}|\d{2}(?: \d{2}){2,3}|\d+").expect("num regex")
});

/// `Some("security")`, `Some("screener")` or `None`. `sender` is `Name <addr>` or an address.
pub fn class(
    sender: &str,
    subject: &str,
    body_head: &str,
    bulk: bool,
    container: &str,
) -> Option<&'static str> {
    if security(sender, subject, body_head, bulk) {
        Some("security")
    } else if container == "screener" {
        Some("screener")
    } else {
        None
    }
}

fn security(sender: &str, subject: &str, body_head: &str, bulk: bool) -> bool {
    let subject = shape::line(subject, 500).to_lowercase();
    if SUBJECT.iter().any(|k| subject.contains(k))
        || subject
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| SUBJECT_WORDS.contains(&w))
    {
        return true;
    }
    // A code word next to a number in the subject, from anyone.
    if has_code(&subject, true) {
        return true;
    }
    let addr = address(sender);
    if SENDER.iter().any(|k| addr.contains(k)) {
        return true;
    }
    let local = addr.split('@').next().unwrap_or("");
    let machine = bulk || MACHINE.iter().any(|k| local.contains(k));
    machine && has_code(&head(body_head), false)
}

fn address(sender: &str) -> String {
    let s = match (sender.rfind('<'), sender.rfind('>')) {
        (Some(a), Some(b)) if a < b => &sender[a + 1..b],
        _ => sender,
    };
    shape::line(s, 320).to_lowercase()
}

/// First 500 chars of the cleaned body, lower-cased.
fn head(body: &str) -> String {
    let start: String = body.chars().take(4000).collect();
    shape::clean(&start, false, 500)
        .chars()
        .take(500)
        .collect::<String>()
        .to_lowercase()
}

/// A standalone 4-8 digit token, plain or grouped (`123 456`, `1234-5678`, `12 34 56`; no dashed pairs: dates): after a code word within 40 chars, or 6+ digits
/// with no reference word within 30 chars before it (`need_word`: only the first case).
fn has_code(text: &str, need_word: bool) -> bool {
    NUM.find_iter(text).any(|m| {
        let tok = m.as_str();
        let digits = tok.chars().filter(char::is_ascii_digit).count();
        if !(4..=8).contains(&digits) {
            return false;
        }
        let before = &text[..m.start()];
        let after = &text[m.end()..];
        let prev = before.chars().next_back();
        if prev.is_some_and(|c| c.is_alphanumeric() || "#./,:+-€$£".contains(c)) {
            return false;
        }
        let mut next = after.chars();
        match next.next() {
            Some(c) if c.is_alphanumeric() || c == '%' || c == '€' => return false,
            Some('.' | ',' | ':' | '/' | '-')
                if next.next().is_some_and(|c| c.is_ascii_digit()) =>
            {
                return false;
            }
            _ => {}
        }
        let tail = after.trim_start();
        if ["eur", "usd", "chf", "€", "$", "£"]
            .iter()
            .any(|c| tail.starts_with(c))
        {
            return false;
        }
        if has_word(window(before, 40), &CODE_WORDS) {
            return true;
        }
        if need_word {
            return false;
        }
        let near = window(before, 30);
        digits >= 6 && !near.contains('#') && !has_word(near, &REF_WORDS)
    })
}

/// A word equals a listed word, or (listed words of 4+ letters) starts or ends with it.
fn has_word(text: &str, list: &[&str]) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|w| {
        list.iter()
            .any(|r| w == *r || (r.len() >= 4 && (w.starts_with(r) || w.ends_with(r))))
    })
}

fn window(before: &str, n: usize) -> &str {
    let skip = before.chars().count().saturating_sub(n);
    before
        .char_indices()
        .nth(skip)
        .map_or(before, |(i, _)| &before[i..])
}
