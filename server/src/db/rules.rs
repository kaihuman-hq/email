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

/// Domain part of a normalized pattern (`@x.com` and `a@x.com` → `x.com`).
pub fn pattern_domain(pattern: &str) -> &str {
    pattern.rsplit_once('@').map_or(pattern, |(_, d)| d)
}

/// Filters of the sender rules view. Empty fields do not filter.
#[derive(Debug, Clone, Default)]
pub struct RuleFilter {
    /// Substring of the pattern or of a sender display name seen for it.
    pub q: String,
    /// Exact domain (`x.com`; a leading `@` is ignored).
    pub domain: String,
    pub decision: Option<RuleAction>,
}

/// Rules passing `f`, ordered by pattern.
pub fn filter_rules(conn: &Connection, f: &RuleFilter) -> DbResult<Vec<SenderRule>> {
    let q = f.q.trim().to_ascii_lowercase();
    let domain = f.domain.trim().trim_start_matches('@').to_ascii_lowercase();
    // Addresses whose display name contains `q`.
    let named: Vec<String> = if q.is_empty() {
        Vec::new()
    } else {
        let mut stmt = conn.prepare_cached(
            "SELECT DISTINCT lower(from_addr) FROM messages WHERE instr(lower(from_name), ?1) > 0",
        )?;
        let rows = stmt.query_map([&q], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<_, _>>()?
    };
    Ok(list_rules(conn)?
        .into_iter()
        .filter(|r| f.decision.is_none_or(|d| d == r.action))
        .filter(|r| domain.is_empty() || pattern_domain(&r.pattern) == domain)
        .filter(|r| {
            q.is_empty()
                || r.pattern.contains(&q)
                || named.iter().any(|a| pattern_matches(&r.pattern, a))
        })
        .collect())
}

/// Rules grouped by domain (sorted by domain; rules keep their order), with counts via `len()`.
pub fn group_by_domain(rules: Vec<SenderRule>) -> Vec<(String, Vec<SenderRule>)> {
    let mut groups: std::collections::BTreeMap<String, Vec<SenderRule>> = Default::default();
    for r in rules {
        groups
            .entry(pattern_domain(&r.pattern).to_string())
            .or_default()
            .push(r);
    }
    groups.into_iter().collect()
}

/// Distinct domains with their rule counts, for the domain filter.
pub fn domain_counts(conn: &Connection) -> DbResult<Vec<(String, usize)>> {
    Ok(domain_counts_of(&list_rules(conn)?))
}

/// [`domain_counts`] over rules already loaded.
pub fn domain_counts_of(rules: &[SenderRule]) -> Vec<(String, usize)> {
    group_by_domain(rules.to_vec())
        .into_iter()
        .map(|(d, v)| (d, v.len()))
        .collect()
}

/// Set the decision of existing rules; returns the rules as saved. `target` applies to
/// `allow` (default: the rule's own container, or `needs-answer` when it was a block).
/// Unknown patterns are skipped.
pub fn bulk_set(
    conn: &Connection,
    patterns: &[String],
    action: RuleAction,
    target: Option<Container>,
) -> DbResult<Vec<SenderRule>> {
    let mut out = Vec::new();
    for p in patterns {
        let Some(old) = get_rule(conn, p)? else {
            continue;
        };
        let to = target.unwrap_or(if old.action == RuleAction::Block {
            Container::NeedsAnswer
        } else {
            old.target_container
        });
        out.push(upsert_rule(conn, &old.pattern, action, to)?);
    }
    Ok(out)
}

/// Delete rules; returns how many existed.
pub fn bulk_delete(conn: &Connection, patterns: &[String]) -> DbResult<usize> {
    let mut n = 0;
    for p in patterns {
        n += usize::from(delete_rule(conn, p)?);
    }
    Ok(n)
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

    fn seeded(c: &Connection) {
        upsert_rule(c, "@news.com", RuleAction::Allow, Container::Feed).unwrap();
        upsert_rule(c, "a@news.com", RuleAction::Block, Container::Feed).unwrap();
        upsert_rule(c, "bob@co.org", RuleAction::Allow, Container::NeedsAnswer).unwrap();
    }

    #[test]
    fn filter_and_group() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            seeded(c);
            let f = |q: &str, d: &str, a| RuleFilter {
                q: q.into(),
                domain: d.into(),
                decision: a,
            };
            assert_eq!(filter_rules(c, &f("", "", None))?.len(), 3);
            assert_eq!(filter_rules(c, &f("NEWS", "", None))?.len(), 2);
            assert_eq!(filter_rules(c, &f("", "@co.org", None))?.len(), 1);
            let blocked = filter_rules(c, &f("", "", Some(RuleAction::Block)))?;
            assert_eq!(blocked[0].pattern, "a@news.com");
            assert!(filter_rules(c, &f("zzz", "", None))?.is_empty());
            // Display names of stored mail match too.
            c.execute(
                "INSERT INTO threads (gm_thrid, subject, snippet, last_message_at, container) VALUES (1, 's', '', 1, 'feed')",
                [],
            )?;
            c.execute(
                "INSERT INTO messages (gm_msgid, gm_thrid, imap_uid, message_id_header, from_addr, from_name, to_addrs, subject, body_text, received_at)
                 VALUES (1, 1, 1, '<a>', 'Bob@co.org', 'Robert Tables', '[]', 's', '', 1)",
                [],
            )?;
            let hits = filter_rules(c, &f("tables", "", None))?;
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].pattern, "bob@co.org");
            let g = group_by_domain(list_rules(c)?);
            let shape: Vec<_> = g.iter().map(|(d, v)| (d.as_str(), v.len())).collect();
            assert_eq!(shape, [("co.org", 1), ("news.com", 2)]);
            assert_eq!(domain_counts(c)?, [("co.org".to_string(), 1), ("news.com".to_string(), 2)]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn bulk_set_and_delete() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            seeded(c);
            let pats: Vec<String> = ["A@news.com", "@news.com", "ghost@x.com"]
                .map(String::from)
                .into();
            let out = bulk_set(c, &pats, RuleAction::Block, None)?;
            assert_eq!(out.len(), 2);
            assert!(out.iter().all(|r| r.target_container == Container::Done));
            // Block -> allow without target falls back to needs-answer; allow keeps its own.
            let out = bulk_set(c, &pats, RuleAction::Allow, None)?;
            assert!(
                out.iter()
                    .all(|r| r.target_container == Container::NeedsAnswer)
            );
            let out = bulk_set(
                c,
                &["bob@co.org".into()],
                RuleAction::Allow,
                Some(Container::Feed),
            )?;
            assert_eq!(out[0].target_container, Container::Feed);
            assert_eq!(bulk_delete(c, &pats)?, 2);
            assert_eq!(list_rules(c)?.len(), 1);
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
