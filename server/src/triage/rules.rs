//! Deterministic triage (spec §7.3).

use rusqlite::Connection;

use crate::db::rules::{RuleAction, match_sender};
use crate::db::{Container, DbResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriageDecision {
    pub container: Container,
    /// No rule matched but `List-Unsubscribe` present: suggest `feed` in Screener UI.
    pub suggest_feed: bool,
}

/// Decide the container for a new incoming message.
///
/// * `current`: the thread's container if it already exists.
/// * `from_is_own`: sender is one of the user's identities.
pub fn decide(
    conn: &Connection,
    from_addr: &str,
    current: Option<Container>,
    from_is_own: bool,
    has_list_unsubscribe: bool,
) -> DbResult<TriageDecision> {
    let keep = |c| TriageDecision {
        container: c,
        suggest_feed: false,
    };
    if from_is_own {
        return Ok(keep(current.unwrap_or(Container::Done)));
    }
    // 1. Auto-clear waiting.
    if current == Some(Container::Waiting) {
        return Ok(keep(Container::NeedsAnswer));
    }
    // 2. Sender rules.
    if let Some(rule) = match_sender(conn, from_addr)? {
        return Ok(keep(match rule.action {
            RuleAction::Block => Container::Done,
            RuleAction::Allow => rule.target_container,
        }));
    }
    // Existing threads keep their container.
    if let Some(c) = current {
        return Ok(keep(c));
    }
    // 3/4. Unknown sender → screener (+ feed hint).
    Ok(TriageDecision {
        container: Container::Screener,
        suggest_feed: has_list_unsubscribe,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::rules::upsert_rule;

    #[test]
    fn triage_order() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_rule(c, "@news.com", RuleAction::Allow, Container::Feed)?;
            upsert_rule(c, "spam@bad.com", RuleAction::Block, Container::Feed)?;
            let d = |from, cur, own, lu| decide(c, from, cur, own, lu).map(|d| d.container);
            assert_eq!(d("a@news.com", None, false, false)?, Container::Feed);
            assert_eq!(d("spam@bad.com", None, false, false)?, Container::Done);
            assert_eq!(
                d("a@news.com", Some(Container::Waiting), false, false)?,
                Container::NeedsAnswer
            );
            assert_eq!(
                d("me@x.com", Some(Container::Waiting), true, false)?,
                Container::Waiting
            );
            assert_eq!(
                d("who@x.com", Some(Container::PaperTrail), false, false)?,
                Container::PaperTrail
            );
            let u = decide(c, "who@x.com", None, false, true)?;
            assert_eq!(
                u,
                TriageDecision {
                    container: Container::Screener,
                    suggest_feed: true
                }
            );
            Ok(())
        })
        .unwrap();
    }
}
