//! Machine mail never waits in Needs answer (zero round 2). A sender let in through the
//! Screener (`y` = Needs answer) keeps sending notices from no-reply addresses that nobody can
//! answer; they filled the one list the zero count watches. A new thread that triage put in
//! Needs answer goes where its notice kind belongs instead (Records by default), unless it
//! is a login code (wanted now) or has a deadline within a day.
//!
//! Round 3 adds two kinds of people mail that ask nothing of the owner: a group mail where
//! none of the owner's addresses is in To or Cc (Bcc, lists of parents or members) and a
//! pitch for a newsletter placement ([`super::pitch`]). Both go to Feed, only for senders the
//! owner never wrote to. Nothing here deletes or archives in a way that hides mail: Feed is a
//! list the owner reads.

use crate::db::Container;
use crate::workflow::notice::Kind;

use super::dest::suggest_dest;

/// What a new machine thread knows when triage is done.
#[derive(Debug, Clone, Copy, Default)]
pub struct Machine {
    /// From a no-reply style address or `Auto-Submitted` ([`crate::workflow::is_automated`]).
    pub automated: bool,
    /// Mailing-list / bulk headers.
    pub bulk: bool,
    pub kind: Option<Kind>,
    /// A deadline was found ([`crate::workflow::deadline::find`]).
    pub deadline: bool,
    /// ... and it is too close for a reminder the day before.
    pub due_soon: bool,
    /// Sent to two or more other people, none of my addresses in To / Cc, from a sender I
    /// never wrote to ([`bcc_only`]).
    pub bcc: bool,
    /// A placement ask from a sender I never wrote to ([`super::pitch::is_pitch`]).
    pub pitch: bool,
}

/// Recipients in To / Cc that show the mail was not addressed to me: at least two, none of
/// them mine. One foreign address is often an alias or a forward of mine, so it is not enough.
pub fn bcc_only<'a>(
    to_cc: impl IntoIterator<Item = &'a String>,
    is_own: impl Fn(&str) -> bool,
) -> bool {
    let mut n = 0;
    for a in to_cc {
        let addr = crate::db::contacts::parse_addr(a).map_or_else(|| a.clone(), |(_, e)| e);
        if is_own(&addr) {
            return false;
        }
        n += 1;
    }
    n >= 2
}

/// The container for a new thread that triage put in `decided`.
pub fn redirect(decided: Container, m: Machine) -> Container {
    if m.pitch && matches!(decided, Container::NeedsAnswer | Container::Screener) {
        return Container::Feed;
    }
    if decided == Container::NeedsAnswer && m.bcc && !m.automated {
        return Container::Feed;
    }
    if decided != Container::NeedsAnswer || !m.automated {
        return decided;
    }
    if m.kind == Some(Kind::Code) || (m.deadline && m.due_soon) {
        return decided;
    }
    suggest_dest(m.kind.map(Kind::as_str), m.bulk)
        .filter(|c| *c != Container::Done || !m.deadline)
        .unwrap_or(Container::PaperTrail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(kind: Option<Kind>) -> Machine {
        Machine {
            automated: true,
            kind,
            ..Machine::default()
        }
    }

    #[test]
    fn people_and_other_containers_are_left_alone() {
        let person = Machine::default();
        assert_eq!(
            redirect(Container::NeedsAnswer, person),
            Container::NeedsAnswer
        );
        assert_eq!(redirect(Container::Feed, bot(None)), Container::Feed);
        assert_eq!(
            redirect(Container::Screener, bot(None)),
            Container::Screener
        );
    }

    #[test]
    fn machine_mail_leaves_needs_answer_by_kind() {
        let na = Container::NeedsAnswer;
        assert_eq!(redirect(na, bot(None)), Container::PaperTrail);
        assert_eq!(
            redirect(na, bot(Some(Kind::Account))),
            Container::PaperTrail
        );
        assert_eq!(
            redirect(na, bot(Some(Kind::Security))),
            Container::PaperTrail
        );
        assert_eq!(redirect(na, bot(Some(Kind::Review))), Container::Done);
        let news = Machine {
            bulk: true,
            ..bot(None)
        };
        assert_eq!(redirect(na, news), Container::Feed);
    }

    #[test]
    fn bcc_group_mail_and_pitches_go_to_feed() {
        let na = Container::NeedsAnswer;
        let group = Machine {
            bcc: true,
            ..Machine::default()
        };
        assert_eq!(redirect(na, group), Container::Feed);
        assert_eq!(
            redirect(Container::Screener, group),
            Container::Screener,
            "a Bcc stranger is still screened"
        );
        let pitch = Machine {
            pitch: true,
            ..Machine::default()
        };
        assert_eq!(redirect(na, pitch), Container::Feed);
        assert_eq!(redirect(Container::Screener, pitch), Container::Feed);
        assert_eq!(
            redirect(Container::PaperTrail, pitch),
            Container::PaperTrail,
            "an own rule wins"
        );
    }

    #[test]
    fn bcc_only_needs_two_foreign_recipients() {
        let own = |a: &str| a == "me@example.com";
        let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(bcc_only(&v(&["a@x.com", "B <b@x.com>"]), own));
        assert!(!bcc_only(&v(&["a@x.com", "Me <me@example.com>"]), own));
        assert!(
            !bcc_only(&v(&["alias@mine.example"]), own),
            "one may be my alias"
        );
        assert!(!bcc_only(&v(&[]), own));
    }

    #[test]
    fn codes_and_close_deadlines_stay() {
        let na = Container::NeedsAnswer;
        assert_eq!(redirect(na, bot(Some(Kind::Code))), na);
        let soon = Machine {
            deadline: true,
            due_soon: true,
            ..bot(None)
        };
        assert_eq!(redirect(na, soon), na);
        let later = Machine {
            deadline: true,
            ..bot(Some(Kind::Review))
        };
        assert_eq!(redirect(na, later), Container::PaperTrail);
    }
}
