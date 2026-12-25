//! Machine mail never waits in Needs answer (zero round 2). A sender let in through the
//! Screener (`y` = Needs answer) keeps sending notices from no-reply addresses that nobody can
//! answer; they filled the one list the zero count watches. A new thread that triage put in
//! Needs answer goes where its notice kind belongs instead (Records by default), unless it
//! is a login code (wanted now) or has a deadline within a day.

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
}

/// The container for a new thread that triage put in `decided`.
pub fn redirect(decided: Container, m: Machine) -> Container {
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
