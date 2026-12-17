//! Notice kinds (zero plan F3): a pure classifier over sender, subject and a few headers.

use serde::{Deserialize, Serialize};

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
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Code,
        Kind::Shipping,
        Kind::Order,
        Kind::Ci,
        Kind::Security,
        Kind::Receipt,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Code => "code",
            Kind::Shipping => "shipping",
            Kind::Order => "order",
            Kind::Ci => "ci",
            Kind::Security => "security",
            Kind::Receipt => "receipt",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }
}
