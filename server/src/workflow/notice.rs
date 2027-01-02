//! Notice kinds (zero plan F3): a pure classifier over sender, subject and a few headers.

use serde::{Deserialize, Serialize};

use super::Facts;

/// Kind of an automated notice. Stored as `threads.notice_kind` (`as_str`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Code,
    Shipping,
    Order,
    Ci,
    Security,
    Receipt,
    /// Subscription, plan, membership, trial, contract (zero round 2).
    Account,
    /// "Rate your seller", "How did we do?", surveys (zero round 2).
    Review,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Code,
        Kind::Shipping,
        Kind::Order,
        Kind::Ci,
        Kind::Security,
        Kind::Receipt,
        Kind::Account,
        Kind::Review,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Code => "code",
            Kind::Shipping => "shipping",
            Kind::Order => "order",
            Kind::Ci => "ci",
            Kind::Security => "security",
            Kind::Receipt => "receipt",
            Kind::Account => "account",
            Kind::Review => "review",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// Kind of one message from sender, subject and a few headers (never the body). Only
/// automated senders ([`super::is_automated`]) and bulk mail get one; people never do.
/// Precedence: code > security > ci > shipping > order > receipt > account > review.
pub fn kind(f: &Facts<'_>) -> Option<Kind> {
    if !super::is_automated(f) && !f.is_bulk() {
        return None;
    }
    let s = Norm::new(f.subject);
    let ci_header = f
        .header("x-github-reason")
        .is_some_and(|r| r.trim().eq_ignore_ascii_case("ci_activity"));
    if is_code(&s) {
        Some(Kind::Code)
    } else if is_security(&s) {
        Some(Kind::Security)
    } else if ci_header || (s.any_word(CI_WORDS) && ci_ok(f.subject).is_some()) {
        Some(Kind::Ci)
    } else if is_shipping(&s) {
        Some(Kind::Shipping)
    } else if is_order(&s) {
        Some(Kind::Order)
    } else if s.any_word(RECEIPT_WORDS) || s.any_sub(RECEIPT_SUBS) {
        Some(Kind::Receipt)
    } else if is_account(&s) {
        Some(Kind::Account)
    } else if !ci_header && f.header("x-github-reason").is_none() && is_review(&s) {
        Some(Kind::Review)
    } else {
        None
    }
}

/// A shipping, order or receipt notice from a role address (`info@`, `orders@`,
/// `invoice+statements@`) that is not a reply. Shops and payment services often send from
/// such an address without any no-reply marker, so [`kind`] never sees them as machine mail
/// and their receipts waited in Needs answer. People's addresses and replies get `None`.
pub fn role_transactional(f: &Facts<'_>) -> Option<Kind> {
    if is_reply(f.subject) || !role_local(f.from_addr) {
        return None;
    }
    let s = Norm::new(f.subject);
    if is_shipping(&s) {
        Some(Kind::Shipping)
    } else if is_order(&s) {
        Some(Kind::Order)
    } else if s.any_word(RECEIPT_WORDS) || s.any_sub(RECEIPT_SUBS) {
        Some(Kind::Receipt)
    } else {
        None
    }
}

/// A shipping, order, receipt or account notice (plans, contracts, terms of service) from any
/// address, when it is not a reply. The caller uses it only for senders the owner never wrote
/// to: a shop or service writing from `support@` / `hello@` / `brand@brand.com` is not a
/// person waiting for an answer (zero round 3). People the owner writes to never get here.
pub fn stranger_notice(f: &Facts<'_>) -> Option<Kind> {
    if is_reply(f.subject) {
        return None;
    }
    let s = Norm::new(f.subject);
    if is_shipping(&s) {
        Some(Kind::Shipping)
    } else if is_order(&s) {
        Some(Kind::Order)
    } else if s.any_word(RECEIPT_WORDS) || s.any_sub(RECEIPT_SUBS) {
        Some(Kind::Receipt)
    } else if is_account(&s) {
        Some(Kind::Account)
    } else {
        None
    }
}

/// Local parts that name a function, not a person (first `+` / `.` / `-` / `_` word).
const ROLE_LOCALS: &[&str] = &[
    "info",
    "invoice",
    "invoices",
    "billing",
    "receipt",
    "receipts",
    "order",
    "orders",
    "shop",
    "store",
    "statements",
    "payments",
    "rechnung",
    "rechnungen",
    "bestellung",
    "kundenservice",
    "service",
];

fn role_local(from: &str) -> bool {
    let local = from
        .trim()
        .rsplit_once('@')
        .map_or("", |(l, _)| l)
        .to_ascii_lowercase();
    let first = local.split(['+', '.', '-', '_']).next().unwrap_or("");
    ROLE_LOCALS.contains(&first)
}

fn is_reply(subject: &str) -> bool {
    let head = subject.trim_start().to_ascii_lowercase();
    ["re:", "aw:", "fwd:", "fw:", "wg:", "antw:"]
        .iter()
        .any(|p| head.starts_with(p))
}

/// CI outcome from a subject: `Some(true)` ok, `Some(false)` failed, `None` unknown.
/// "fixed" wins over a failure word ("Build fixed (was broken)").
pub fn ci_ok(subject: &str) -> Option<bool> {
    let s = Norm::new(subject);
    if s.word("fixed") {
        Some(true)
    } else if s.any_word(&["failed", "failing", "failure", "broken", "fehlgeschlagen"]) {
        Some(false)
    } else if s.any_word(&[
        "succeeded",
        "passed",
        "success",
        "successful",
        "successfully",
        "erfolgreich",
    ]) {
        Some(true)
    } else {
        None
    }
}

const CI_WORDS: &[&str] = &[
    "ci",
    "build",
    "builds",
    "deploy",
    "deployment",
    "deployed",
    "pipeline",
    "workflow",
    "run",
    "checks",
    "job",
    "tests",
];
const RECEIPT_WORDS: &[&str] = &[
    "receipt", "invoice", "payment", "quittung", "beleg", "belege", "purchase",
];
const RECEIPT_SUBS: &[&str] = &[
    "rechnung",
    "zahlung",
    "sparplan",
    "kaufbeleg",
    "zahlungsbeleg",
];

fn is_code(s: &Norm) -> bool {
    const PHRASES: &[&str] = &[
        "otp",
        "2fa",
        "passcode",
        "verification code",
        "login code",
        "sign in code",
        "security code",
        "your code",
        "dein code",
        "ihr code",
        "one time code",
        "one time password",
        "login link",
        "sign in link",
        "magic link",
    ];
    const SUBS: &[&str] = &[
        "bestätigungscode",
        "sicherheitscode",
        "einmalcode",
        "anmeldecode",
        "verifizierungscode",
        "einmalpasswort",
        "bestätigungslink",
        "anmeldelink",
    ];
    s.any_word(PHRASES)
        || s.any_sub(SUBS)
        || (s.any_word(&["code", "codes"]) && s.has_digits(4..=8))
}

fn is_security(s: &Norm) -> bool {
    s.any_word(&[
        "new sign in",
        "new login",
        "new device",
        "unusual sign in",
        "password changed",
        "password was changed",
        "password has been changed",
        "reset your password",
        "password reset",
        "security alert",
        "neue anmeldung",
        "neues gerät",
        "passwort geändert",
        "passwort wurde geändert",
        "passwort zurücksetzen",
        "sicherheitswarnung",
    ])
}

fn is_shipping(s: &Norm) -> bool {
    s.any_word(&[
        "shipped",
        "out for delivery",
        "delivered",
        "dispatched",
        "shipment",
        "on its way",
        "your package",
        "your parcel",
        "zugestellt",
        "versandt",
        "versendet",
        "sendung",
        "im versand",
    ]) || s.any_sub(&["zustellung", "versandbestätigung", "sendungsverfolgung"])
}

fn is_order(s: &Norm) -> bool {
    (s.word("order")
        && s.any_word(&[
            "confirmed",
            "confirmation",
            "cancelled",
            "canceled",
            "received",
            "placed",
        ]))
        || s.word("your order")
        || s.any_sub(&[
            "bestellung",
            "bestellbest",
            "storniert",
            "stornierung",
            "auftragsbest",
        ])
}

fn is_account(s: &Norm) -> bool {
    s.any_word(&[
        "subscription",
        "subscriptions",
        "membership",
        "renewal",
        "free trial",
        "your trial",
        "trial ends",
        "your plan",
        "pro plan",
        "introductory price",
        "price change",
        "abo",
        "abonnement",
        "mitgliedschaft",
        "kündigung",
        "gekündigt",
        "vertrag",
        "tarif",
        "preisänderung",
        "probeabo",
        // Terms and policy updates (zero round 3): kept in Records, nothing to answer.
        "terms of service",
        "terms of use",
        "terms and conditions",
        "privacy policy",
        "nutzungsbedingungen",
        "agb",
        "datenschutzerklärung",
        "datenschutzhinweise",
        "datenschutzbestimmungen",
        "vertragsupdate",
    ]) || s.any_sub(&["vertragsverlängerung", "aboverlängerung"])
}

/// Requests to rate or review; a bare "review" or "feedback" is not enough (code reviews).
fn is_review(s: &Norm) -> bool {
    s.any_word(&[
        "rate your",
        "rate us",
        "rate the",
        "leave a review",
        "write a review",
        "how did we do",
        "how was your",
        "share your feedback",
        "your feedback",
        "survey",
        "bewerte",
        "bewerten",
        "bewertung",
        "wie war",
        "umfrage",
        "deine meinung",
        "ihre meinung",
    ])
}

/// Lowercase subject with every non-alphanumeric char as one space, padded: ` a b `.
struct Norm(String);

impl Norm {
    fn new(subject: &str) -> Self {
        let mut out = String::from(" ");
        for c in subject.chars() {
            if c.is_alphanumeric() {
                out.extend(c.to_lowercase());
            } else if !out.ends_with(' ') {
                out.push(' ');
            }
        }
        if !out.ends_with(' ') {
            out.push(' ');
        }
        Norm(out)
    }

    /// Word or phrase on word bounds.
    fn word(&self, w: &str) -> bool {
        self.0.contains(&format!(" {w} "))
    }

    fn any_word(&self, ws: &[&str]) -> bool {
        ws.iter().any(|w| self.word(w))
    }

    fn any_sub(&self, subs: &[&str]) -> bool {
        subs.iter().any(|x| self.0.contains(x))
    }

    /// A token of only digits whose length is in `len`.
    fn has_digits(&self, len: std::ops::RangeInclusive<usize>) -> bool {
        self.0
            .split(' ')
            .any(|t| len.contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit()))
    }
}

#[cfg(test)]
mod tests;
