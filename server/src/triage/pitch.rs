//! Pitches (zero round 3): a stranger asking for a link, a mention or a paid spot in a
//! newsletter or on a site ("one for the tools section", "would this fit a future issue",
//! "a source for your page on …"). They read like personal mail, so they sat in the Screener
//! or in Needs answer. Triage puts them in Feed in one "Pitches" stack to look through once a
//! week ([`redirect`](super::machine::redirect)); nothing is deleted. Only the subject and the
//! start of the body are read, and only for new threads from senders the owner never wrote to.

use crate::workflow::Group;

/// Stack of the pitch pile in Feed.
pub const GROUP_KIND: &str = "pitch";
pub const GROUP_KEY: &str = "pitch:all";
pub const GROUP_TITLE: &str = "Pitches";

/// Body characters read (the ask is in the first lines).
const BODY_HEAD: usize = 1500;

/// Phrases of a placement ask, lowercase, on word bounds.
const PHRASES: &[&str] = &[
    "tools section",
    "links section",
    "design links",
    "future issue",
    "next issue",
    "upcoming issue",
    "your newsletter",
    "your roundup",
    "your roundups",
    "your readers",
    "your audience",
    "link suggestion",
    "link exchange",
    "guest post",
    "sponsored post",
    "paid placement",
    "paid placements",
    "backlink",
    "backlinks",
    "would this fit",
    "in case it suits",
    "worth a mention",
    "worth including",
    "your page on",
    "you link to",
    "partner enquiry",
    "partner inquiry",
    "sponsorship opportunity",
    "collaboration opportunity",
];

/// Subject-only openers ("One for the tools section", "A type link for …").
const SUBJECT_OPENERS: &[&str] = &[
    "one for the",
    "a link for",
    "link for your",
    "a follow up to the",
];

/// A new thread that asks for a placement.
pub fn is_pitch(subject: &str, body: &str) -> bool {
    let subj = words(subject);
    if SUBJECT_OPENERS
        .iter()
        .any(|p| subj.starts_with(&format!(" {p} ")))
    {
        return true;
    }
    let head: String = body.chars().take(BODY_HEAD).collect();
    let text = format!("{subj}{}", words(&head));
    PHRASES.iter().any(|p| text.contains(&format!(" {p} ")))
}

/// The stack a pitch joins in Feed.
pub fn group() -> Group {
    Group {
        kind: GROUP_KIND.into(),
        key: GROUP_KEY.into(),
        title: GROUP_TITLE.into(),
    }
}

/// Lowercase words joined by single spaces, with a space at both ends.
fn words(s: &str) -> String {
    let mut out = String::from(" ");
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_asks_are_pitches() {
        assert!(is_pitch("One for the tools section", "Hi, here is a tool."));
        assert!(is_pitch("Link suggestion: a small CLI tool", ""));
        assert!(is_pitch(
            "A link",
            "Hi, one for the design links in your newsletter."
        ));
        assert!(is_pitch(
            "A test that flips on a tie",
            "Hi, would this fit a future issue? We found ..."
        ));
        assert!(is_pitch(
            "One more source",
            "I just read your page on static sites and saw that you link to a guide."
        ));
        assert!(is_pitch("Partner enquiry about a listing", ""));
        assert!(is_pitch("A follow-up to the link in issue 12", "Hello,"));
    }

    #[test]
    fn ordinary_mail_is_not() {
        assert!(!is_pitch("Lunch next week?", "Are you free on Tuesday?"));
        assert!(!is_pitch(
            "Bug in issue 12",
            "The parser crashes on this input, see issue 12."
        ));
        assert!(!is_pitch("Re: Angebot", "Gerne komme ich am Montag."));
        assert!(!is_pitch("Your order has shipped", "Tracking number 123"));
    }

    #[test]
    fn only_the_start_of_the_body_is_read() {
        let body = format!("{}would this fit", "x ".repeat(BODY_HEAD));
        assert!(!is_pitch("Hello", &body));
    }
}
