//! `sender_rules`: screener decisions. Patterns are lowercase exact addresses
//! (`boss@co.com`) or domains (`@substack.com`).

use std::fmt;
use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{Container, DbResult, now_unix};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleAction {
    Allow,
    Block,
}

impl RuleAction {
    pub fn as_str(self) -> &'static str {
        match self {
            RuleAction::Allow => "allow",
            RuleAction::Block => "block",
        }
    }
}

impl fmt::Display for RuleAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RuleAction {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "allow" => Ok(RuleAction::Allow),
            "block" => Ok(RuleAction::Block),
            _ => Err(format!("unknown rule action `{s}`")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SenderRule {
    pub pattern: String,
    pub action: RuleAction,
    pub target_container: Container,
    pub created_at: i64,
}

impl SenderRule {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        let action: String = r.get("action")?;
        let target: String = r.get("target_container")?;
        Ok(Self {
            pattern: r.get("pattern")?,
            action: action.parse().unwrap_or(RuleAction::Allow),
            target_container: target.parse().unwrap_or(Container::Screener),
            created_at: r.get("created_at")?,
        })
    }
}

/// Normalize a user-entered pattern: trim + lowercase; `domain.com` → `@domain.com`.
pub fn normalize_pattern(p: &str) -> String {
    let p = p.trim().to_ascii_lowercase();
    if p.contains('@') { p } else { format!("@{p}") }
}

/// Domain pattern (`@domain`) for an address, if it has one.
pub fn domain_pattern(addr: &str) -> Option<String> {
    let addr = addr.trim().to_ascii_lowercase();
    let (_, domain) = addr.rsplit_once('@')?;
    (!domain.is_empty()).then(|| format!("@{domain}"))
}

/// Insert or replace a rule. `block` rules always target `done`.
pub fn upsert_rule(
    conn: &Connection,
    pattern: &str,
    action: RuleAction,
    target: Container,
) -> DbResult<SenderRule> {
    let rule = SenderRule {
        pattern: normalize_pattern(pattern),
        action,
        target_container: if action == RuleAction::Block {
            Container::Done
        } else {
            target
        },
        created_at: now_unix(),
    };
    conn.execute(
        "INSERT INTO sender_rules (pattern, action, target_container, created_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(pattern) DO UPDATE SET action = excluded.action,
            target_container = excluded.target_container, created_at = excluded.created_at",
        params![
            rule.pattern,
            rule.action.as_str(),
            rule.target_container.as_str(),
            rule.created_at
        ],
    )?;
    Ok(rule)
}

/// Outcome of [`remember_sender`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remembered {
    /// Saved. `previous`: the target of the allow rule it replaced (undo restores it);
    /// `None` = newly created (undo deletes it).
    Saved {
        rule: SenderRule,
        previous: Option<Container>,
    },
    /// The address is blocked: nothing changed (a block is never overwritten from here).
    Blocked(SenderRule),
}

/// "Always from this sender": allow rule `addr → target`, replacing an allow rule for that
/// exact address but never a block rule.
pub fn remember_sender(conn: &Connection, addr: &str, target: Container) -> DbResult<Remembered> {
    let old = get_rule(conn, addr)?;
    if let Some(r) = old.as_ref().filter(|r| r.action == RuleAction::Block) {
        return Ok(Remembered::Blocked(r.clone()));
    }
    Ok(Remembered::Saved {
        rule: upsert_rule(conn, addr, RuleAction::Allow, target)?,
        previous: old.map(|r| r.target_container),
    })
}

pub fn delete_rule(conn: &Connection, pattern: &str) -> DbResult<bool> {
    Ok(conn.execute(
        "DELETE FROM sender_rules WHERE pattern = ?1",
        [normalize_pattern(pattern)],
    )? > 0)
}

pub fn get_rule(conn: &Connection, pattern: &str) -> DbResult<Option<SenderRule>> {
    Ok(conn
        .query_row(
            "SELECT * FROM sender_rules WHERE pattern = ?1",
            [normalize_pattern(pattern)],
            SenderRule::from_row,
        )
        .optional()?)
}

pub fn list_rules(conn: &Connection) -> DbResult<Vec<SenderRule>> {
    let mut stmt = conn.prepare_cached("SELECT * FROM sender_rules ORDER BY pattern")?;
    let rows = stmt.query_map([], SenderRule::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Whether normalized `pattern` (`a@b.com` or `@b.com`) covers `addr`.
pub fn pattern_matches(pattern: &str, addr: &str) -> bool {
    let addr = addr.trim().to_ascii_lowercase();
    if pattern.starts_with('@') {
        domain_pattern(&addr).as_deref() == Some(pattern)
    } else {
        addr == pattern
    }
}

/// Rule for a sender: exact address first, then `@domain`.
pub fn match_sender(conn: &Connection, from_addr: &str) -> DbResult<Option<SenderRule>> {
    let exact = from_addr.trim().to_ascii_lowercase();
    if exact.contains('@')
        && let Some(r) = get_rule(conn, &exact)?
    {
        return Ok(Some(r));
    }
    match domain_pattern(&exact) {
        Some(d) => get_rule(conn, &d),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn crud_and_matching() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_rule(c, "Substack.com", RuleAction::Allow, Container::Feed)?;
            upsert_rule(
                c,
                "boss@substack.com",
                RuleAction::Allow,
                Container::NeedsAnswer,
            )?;
            let blocked = upsert_rule(c, "@spam.biz", RuleAction::Block, Container::Feed)?;
            assert_eq!(blocked.target_container, Container::Done);

            let r = match_sender(c, "Boss@Substack.com")?.unwrap();
            assert_eq!(r.target_container, Container::NeedsAnswer);
            let r = match_sender(c, "news@substack.com")?.unwrap();
            assert_eq!(r.pattern, "@substack.com");
            assert_eq!(r.target_container, Container::Feed);
            assert_eq!(
                match_sender(c, "x@spam.biz")?.unwrap().action,
                RuleAction::Block
            );
            assert!(match_sender(c, "who@else.org")?.is_none());
            assert!(match_sender(c, "garbage")?.is_none());

            // Replace.
            upsert_rule(c, "@substack.com", RuleAction::Allow, Container::PaperTrail)?;
            assert_eq!(list_rules(c)?.len(), 3);
            assert_eq!(
                match_sender(c, "news@substack.com")?
                    .unwrap()
                    .target_container,
                Container::PaperTrail
            );
            assert!(pattern_matches("@substack.com", "A@Substack.com"));
            assert!(pattern_matches("a@substack.com", " a@substack.com"));
            assert!(!pattern_matches("@substack.com", "a@sub.substack.com"));
            assert!(!pattern_matches("a@substack.com", "b@substack.com"));
            assert!(delete_rule(c, "@SUBSTACK.com")?);
            assert!(!delete_rule(c, "@substack.com")?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn remember_sender_keeps_blocks_and_reports_replaced_rule() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_rule(c, "bad@x.com", RuleAction::Block, Container::Feed)?;
            assert!(matches!(
                remember_sender(c, "Bad@x.com", Container::Feed)?,
                Remembered::Blocked(r) if r.pattern == "bad@x.com"
            ));
            assert_eq!(get_rule(c, "bad@x.com")?.unwrap().action, RuleAction::Block);
            let Remembered::Saved { previous, .. } =
                remember_sender(c, "a@x.com", Container::Feed)?
            else {
                panic!("not saved")
            };
            assert_eq!(previous, None);
            let Remembered::Saved { rule, previous } =
                remember_sender(c, "a@x.com", Container::PaperTrail)?
            else {
                panic!("not saved")
            };
            assert_eq!(previous, Some(Container::Feed));
            assert_eq!(rule.target_container, Container::PaperTrail);
            Ok(())
        })
        .unwrap();
    }
}
