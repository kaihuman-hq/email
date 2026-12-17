//! `smart_rules` CRUD. Rules run in `position` order (then id); see `workflow::smart`.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::Container;
use super::{DbError, DbResult, now_unix};
use crate::config::Config;
use crate::workflow::smart::{self, Action, CompiledRule, Conditions};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SmartRule {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    pub position: i64,
    pub conditions: Conditions,
    pub actions: Vec<Action>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// User input for create / update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleInput {
    pub name: String,
    pub enabled: bool,
    pub conditions: Conditions,
    pub actions: Vec<Action>,
}

/// Create / update failure: invalid definition vs. storage error.
#[derive(Debug, thiserror::Error)]
pub enum RuleError {
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<rusqlite::Error> for RuleError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e.into())
    }
}

fn check(r: &RuleInput) -> Result<(), RuleError> {
    if r.name.trim().is_empty() {
        return Err(RuleError::Invalid("a rule needs a name".into()));
    }
    smart::validate(&r.conditions, &r.actions).map_err(RuleError::Invalid)
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<SmartRule> {
    let json_err = |e: serde_json::Error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    };
    Ok(SmartRule {
        id: r.get("id")?,
        name: r.get("name")?,
        enabled: r.get("enabled")?,
        position: r.get("position")?,
        conditions: serde_json::from_str(&r.get::<_, String>("conditions_json")?)
            .map_err(json_err)?,
        actions: serde_json::from_str(&r.get::<_, String>("actions_json")?).map_err(json_err)?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
    })
}

/// Insert at the end of the list.
pub fn create(conn: &Connection, r: &RuleInput) -> Result<SmartRule, RuleError> {
    check(r)?;
    let now = now_unix();
    conn.execute(
        "INSERT INTO smart_rules (name, enabled, position, conditions_json, actions_json,
            created_at, updated_at)
         VALUES (?1, ?2, (SELECT COALESCE(MAX(position), 0) + 1 FROM smart_rules), ?3, ?4, ?5, ?5)",
        params![
            r.name.trim(),
            r.enabled,
            serde_json::to_string(&r.conditions).map_err(DbError::from)?,
            serde_json::to_string(&r.actions).map_err(DbError::from)?,
            now
        ],
    )?;
    Ok(get(conn, conn.last_insert_rowid())?.expect("just inserted"))
}

/// Replace name / enabled / conditions / actions. `None` when the rule does not exist.
pub fn update(conn: &Connection, id: i64, r: &RuleInput) -> Result<Option<SmartRule>, RuleError> {
    check(r)?;
    let n = conn.execute(
        "UPDATE smart_rules SET name = ?2, enabled = ?3, conditions_json = ?4, actions_json = ?5,
            updated_at = ?6 WHERE id = ?1",
        params![
            id,
            r.name.trim(),
            r.enabled,
            serde_json::to_string(&r.conditions).map_err(DbError::from)?,
            serde_json::to_string(&r.actions).map_err(DbError::from)?,
            now_unix()
        ],
    )?;
    if n == 0 {
        return Ok(None);
    }
    Ok(get(conn, id)?)
}

pub fn set_enabled(conn: &Connection, id: i64, enabled: bool) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE smart_rules SET enabled = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, enabled, now_unix()],
    )? > 0)
}

/// Move a rule to 1-based `position` (clamped), renumbering the others.
pub fn move_to(conn: &mut Connection, id: i64, position: i64) -> DbResult<bool> {
    let tx = conn.transaction()?;
    let mut ids: Vec<i64> = list(&tx)?.into_iter().map(|r| r.id).collect();
    let Some(i) = ids.iter().position(|x| *x == id) else {
        return Ok(false);
    };
    ids.remove(i);
    let at = (position.max(1) as usize - 1).min(ids.len());
    ids.insert(at, id);
    for (pos, rid) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE smart_rules SET position = ?2 WHERE id = ?1",
            params![rid, pos as i64 + 1],
        )?;
    }
    tx.commit()?;
    Ok(true)
}

pub fn delete(conn: &Connection, id: i64) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM smart_rules WHERE id = ?1", [id])? > 0)
}

// ---- stack rules -----------------------------------------------------------------------

/// A stack rule: the only condition is `group_key equals <key>` and the only action a
/// `move`. Recognised by shape (not by name), so a renamed rule is still updated in place.
fn stack_rule_target(r: &SmartRule, key: &str) -> Option<Container> {
    use crate::workflow::smart::{Field, Op};
    match (r.conditions.conditions.as_slice(), r.actions.as_slice()) {
        ([c], [Action::Move { container }])
            if c.field == Field::GroupKey
                && c.op == Op::Equals
                && !c.negate
                && c.value.trim().eq_ignore_ascii_case(key) =>
        {
            Some(*container)
        }
        _ => None,
    }
}

/// The stack rule of `key` and its target, if any.
pub fn find_stack_rule(conn: &Connection, key: &str) -> DbResult<Option<(SmartRule, Container)>> {
    Ok(list(conn)?
        .into_iter()
        .find_map(|r| stack_rule_target(&r, key).map(|c| (r, c))))
}

/// Stack keys that changed shape: `npm:@scope/pkg` became `npm:@scope`.
fn migrated_key(key: &str) -> Option<String> {
    let rest = key.strip_prefix("npm:@")?;
    let (scope, _) = rest.split_once('/')?;
    Some(format!("npm:@{scope}"))
}

/// Point stack rules on retired stack keys at the new key (once, at start). Of several
/// rules that land on one key the first is kept. Returns the number of rules changed.
pub fn migrate_stack_keys(conn: &Connection) -> Result<usize, RuleError> {
    use crate::workflow::smart::{Field, Op};
    let mut changed = 0;
    for r in list(conn)? {
        let ([c], [Action::Move { .. }]) =
            (r.conditions.conditions.as_slice(), r.actions.as_slice())
        else {
            continue;
        };
        if c.field != Field::GroupKey || c.op != Op::Equals || c.negate {
            continue;
        }
        let Some(new) = migrated_key(&c.value.trim().to_ascii_lowercase()) else {
            continue;
        };
        if find_stack_rule(conn, &new)?.is_some() {
            delete(conn, r.id)?;
        } else {
            let mut input = RuleInput {
                name: r.name.clone(),
                enabled: r.enabled,
                conditions: r.conditions.clone(),
                actions: r.actions.clone(),
            };
            input.conditions.conditions[0].value = new;
            update(conn, r.id, &input)?;
        }
        changed += 1;
    }
    Ok(changed)
}

/// Result of [`upsert_stack_rule`].
#[derive(Debug, Clone)]
pub struct StackRule {
    pub rule: SmartRule,
    /// Newly created (undo deletes it only then).
    pub created: bool,
    /// Target before an update (undo restores it).
    pub previous: Option<Container>,
}

/// One rule per stack key: create `name: group_key = key -> move target`, or point the
/// existing one at `target` (keeping its position and enabled flag).
pub fn upsert_stack_rule(
    conn: &Connection,
    key: &str,
    name: &str,
    target: Container,
) -> Result<StackRule, RuleError> {
    use crate::workflow::smart::{Condition, Field, MatchMode, Op};
    let existing = find_stack_rule(conn, key)?;
    let input = RuleInput {
        name: name.into(),
        enabled: existing.as_ref().is_none_or(|(r, _)| r.enabled),
        conditions: Conditions {
            mode: MatchMode::All,
            conditions: vec![Condition {
                field: Field::GroupKey,
                header: None,
                op: Op::Equals,
                value: key.into(),
                negate: false,
            }],
        },
        actions: vec![Action::Move { container: target }],
    };
    Ok(match existing {
        Some((r, previous)) => StackRule {
            rule: update(conn, r.id, &input)?.expect("rule exists"),
            created: false,
            previous: Some(previous),
        },
        None => StackRule {
            rule: create(conn, &input)?,
            created: true,
            previous: None,
        },
    })
}

pub fn get(conn: &Connection, id: i64) -> DbResult<Option<SmartRule>> {
    Ok(conn
        .query_row("SELECT * FROM smart_rules WHERE id = ?1", [id], from_row)
        .optional()?)
}

/// All rules in evaluation order.
pub fn list(conn: &Connection) -> DbResult<Vec<SmartRule>> {
    let mut stmt = conn.prepare_cached("SELECT * FROM smart_rules ORDER BY position, id")?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Enabled rules, compiled, in order. Rules that no longer compile are skipped (logged).
pub fn load_enabled(conn: &Connection) -> DbResult<Vec<CompiledRule>> {
    Ok(list(conn)?
        .into_iter()
        .filter(|r| r.enabled)
        .filter_map(|r| match smart::compile(r.id, &r.conditions, &r.actions) {
            Ok(c) => Some(c),
            Err(e) => {
                tracing::warn!(rule = r.id, error = %e, "smart rule skipped");
                None
            }
        })
        .collect())
}

/// Latest message of every thread as a rule input source: (gm_thrid, facts).
/// The newest message not sent by the user is used (else the newest one).
pub fn thread_rule_sources(conn: &Connection, cfg: &Config) -> DbResult<Vec<(i64, RuleSource)>> {
    let mut stmt = conn.prepare(
        "SELECT m.gm_thrid, m.from_addr, m.from_name, m.to_addrs, m.cc_addrs, m.subject,
                m.headers_json, t.group_key, t.notice_kind
         FROM messages m JOIN threads t ON t.gm_thrid = m.gm_thrid
         WHERE t.trashed_at IS NULL
         ORDER BY m.gm_thrid, m.received_at DESC, m.id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        let json = |i: usize| -> rusqlite::Result<Vec<String>> {
            Ok(serde_json::from_str(&r.get::<_, String>(i)?).unwrap_or_default())
        };
        let mut to = json(3)?;
        to.extend(json(4)?);
        Ok((
            r.get::<_, i64>(0)?,
            RuleSource {
                from_addr: r.get(1)?,
                from_name: r.get(2)?,
                to,
                subject: r.get(5)?,
                headers: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                group_key: r.get(7)?,
                labels: Vec::new(),
                kind: r.get(8)?,
            },
        ))
    })?;
    let mut out: Vec<(i64, RuleSource)> = Vec::new();
    // Newest message of the current thread while only my own were seen.
    let mut fallback: Option<(i64, RuleSource)> = None;
    let mut done: Option<i64> = None;
    for row in rows {
        let (id, src) = row?;
        if done == Some(id) {
            continue;
        }
        if let Some(f) = fallback.take_if(|(f, _)| *f != id) {
            out.push(f);
        }
        if !cfg.is_own_address(&src.from_addr) {
            fallback = None;
            done = Some(id);
            out.push((id, src));
        } else if fallback.is_none() {
            fallback = Some((id, src));
        }
    }
    out.extend(fallback);
    for (id, src) in &mut out {
        src.labels = super::workflow::thread_labels(conn, *id)?;
    }
    Ok(out)
}

/// Facts of one thread's rule-source message (same choice as [`thread_rule_sources`]:
/// newest message not sent by me, else the newest). `None` for unknown or trashed threads.
pub fn mail_facts(
    conn: &Connection,
    cfg: &Config,
    gm_thrid: i64,
) -> DbResult<Option<smart::MailFacts>> {
    let mut stmt = conn.prepare(
        "SELECT m.from_addr, m.from_name, m.to_addrs, m.cc_addrs, m.subject, m.headers_json,
                t.group_key, t.group_title
         FROM messages m JOIN threads t ON t.gm_thrid = m.gm_thrid
         WHERE m.gm_thrid = ?1 AND t.trashed_at IS NULL
         ORDER BY m.received_at DESC, m.id DESC",
    )?;
    let rows = stmt
        .query_map([gm_thrid], |r| {
            let json = |i: usize| -> rusqlite::Result<Vec<String>> {
                Ok(serde_json::from_str(&r.get::<_, String>(i)?).unwrap_or_default())
            };
            let mut to = json(2)?;
            to.extend(json(3)?);
            let headers: crate::workflow::Headers =
                serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default();
            Ok(smart::MailFacts {
                thrid: gm_thrid,
                from_addr: r.get(0)?,
                from_name: r.get(1)?,
                subject: r.get(4)?,
                list_id: headers.get("list-id").cloned(),
                to_own: to.into_iter().find(|a| cfg.is_own_address(a)),
                group_key: r.get(6)?,
                group_title: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let pick = rows
        .iter()
        .position(|f| !cfg.is_own_address(&f.from_addr))
        .unwrap_or(0);
    Ok(rows.into_iter().nth(pick))
}

/// Owned rule input (see [`RuleSource::input`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleSource {
    pub from_addr: String,
    pub from_name: String,
    pub to: Vec<String>,
    pub subject: String,
    pub headers: crate::workflow::Headers,
    pub group_key: Option<String>,
    pub labels: Vec<String>,
    /// `threads.notice_kind`.
    pub kind: Option<String>,
}

impl RuleSource {
    pub fn input(&self) -> smart::RuleInput<'_> {
        smart::RuleInput {
            from_addr: &self.from_addr,
            from_name: &self.from_name,
            to: &self.to,
            subject: &self.subject,
            headers: &self.headers,
            group_key: self.group_key.as_deref(),
            labels: &self.labels,
            kind: self.kind.as_deref(),
        }
    }
}

/// Outcome of running one rule over stored mail.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ApplyReport {
    /// Matching threads (newest first is not guaranteed).
    pub matched: Vec<i64>,
    /// Threads actually changed (empty for a dry run).
    pub changed: Vec<i64>,
    #[serde(skip)]
    pub ops: Vec<super::workflow::GmailOp>,
}

/// Run `rule` over every stored thread. `dry_run` only counts matches; otherwise the merged
/// Gmail ops (`report.ops`) are stored as `imap_queue` rows in the same transaction.
pub fn apply_to_existing(
    conn: &mut Connection,
    cfg: &Config,
    rule: &CompiledRule,
    dry_run: bool,
) -> DbResult<ApplyReport> {
    let tx = conn.transaction()?;
    let mut report = ApplyReport::default();
    let me: Vec<String> = cfg.identities.iter().map(|i| i.email.clone()).collect();
    for (id, src) in thread_rule_sources(&tx, cfg)? {
        if !rule.matches(&src.input()) {
            continue;
        }
        report.matched.push(id);
        if dry_run {
            continue;
        }
        super::rule_runs::insert(
            &tx,
            now_unix(),
            rule.id,
            "apply",
            id,
            None,
            &src.from_addr,
            &src.subject,
            &rule.actions,
        )?;
        let mut eff = smart::Effects::default();
        for a in &rule.actions {
            eff.push(a);
        }
        let eff = eff.with_dev_label(&cfg.dev.label);
        super::triage_log::record_effects(&tx, id, &eff, "rule", &me, now_unix())?;
        if let Some(applied) = super::workflow::apply_effects(&tx, id, &eff)?
            && (!applied.ops.is_empty() || applied.trashed || eff.needs_action.is_some() || eff.dev)
        {
            report.changed.push(id);
            report.ops.extend(applied.ops);
        }
    }
    report.ops = super::workflow::merge_ops(std::mem::take(&mut report.ops));
    // The Gmail rows go in the same transaction: a failed insert rolls the whole apply back.
    let now = now_unix();
    for op in report.ops.iter().cloned() {
        super::imap_queue::push_gmail_op(&tx, op, now)?;
    }
    tx.commit()?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Container, Db};

    fn input(name: &str) -> RuleInput {
        RuleInput {
            name: name.into(),
            enabled: true,
            conditions: serde_json::from_str(r#"{"conditions":[{"field":"from","value":"x"}]}"#)
                .unwrap(),
            actions: vec![Action::Move {
                container: Container::Feed,
            }],
        }
    }

    #[test]
    fn crud_and_order() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let a = create(c, &input("a")).unwrap();
            let b = create(c, &input("b")).unwrap();
            let d = create(c, &input("c")).unwrap();
            assert_eq!((a.position, b.position, d.position), (1, 2, 3));
            assert!(move_to(c, d.id, 1)?);
            let names: Vec<String> = list(c)?.into_iter().map(|r| r.name).collect();
            assert_eq!(names, vec!["c", "a", "b"]);
            assert!(move_to(c, d.id, 99)?);
            assert_eq!(list(c)?.last().unwrap().id, d.id);
            assert!(!move_to(c, 999, 1)?);

            let mut upd = input("renamed");
            upd.enabled = false;
            let r = update(c, a.id, &upd).unwrap().unwrap();
            assert_eq!((r.name.as_str(), r.enabled), ("renamed", false));
            assert!(update(c, 999, &upd).unwrap().is_none());
            assert_eq!(load_enabled(c)?.len(), 2);
            assert!(set_enabled(c, a.id, true)?);
            assert_eq!(load_enabled(c)?.len(), 3);
            assert!(delete(c, a.id)? && !delete(c, a.id)?);
            assert!(get(c, a.id)?.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn apply_to_existing_mail() {
        use crate::db::threads::{NewMessage, upsert_message};
        let db = Db::open_in_memory().unwrap();
        let cfg = Config::from_toml_str("[gmail]\nusername = \"me@gmail.com\"\n").unwrap();
        db.with_conn(|c| {
            let m = |id: i64, thrid: i64, from: &str, at: i64| NewMessage {
                gm_msgid: id,
                gm_thrid: thrid,
                imap_uid: id as u32,
                from_addr: from.into(),
                subject: "s".into(),
                received_at: at,
                ..Default::default()
            };
            upsert_message(c, &m(1, 10, "a@news.com", 1), Container::Feed)?;
            upsert_message(c, &m(2, 10, "me@gmail.com", 2), Container::Feed)?; // my reply is newer
            upsert_message(c, &m(3, 20, "b@news.com", 3), Container::Done)?;
            upsert_message(c, &m(4, 30, "c@other.com", 4), Container::Feed)?;
            upsert_message(c, &m(5, 40, "me@gmail.com", 5), Container::Waiting)?; // only mine
            let srcs = thread_rule_sources(c, &cfg)?;
            assert_eq!(
                srcs.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
                vec![10, 20, 30, 40]
            );
            assert_eq!(srcs[0].1.from_addr, "a@news.com");
            assert_eq!(srcs[3].1.from_addr, "me@gmail.com");
            let rule = smart::compile(
                1,
                &serde_json::from_str(r#"{"conditions":[{"field":"from","value":"@news.com"}]}"#)
                    .unwrap(),
                &[Action::Archive],
            )
            .unwrap();
            let dry = apply_to_existing(c, &cfg, &rule, true)?;
            assert_eq!((dry.matched.clone(), dry.changed.len()), (vec![10, 20], 0));
            let all = crate::db::rule_runs::Range {
                since: 0,
                until: i64::MAX,
            };
            assert_eq!(crate::db::rule_runs::count(c, all)?, 0); // a dry run logs nothing
            assert_eq!(
                crate::db::threads::get_thread(c, 10)?.unwrap().container,
                "feed"
            );
            let r = apply_to_existing(c, &cfg, &rule, false)?;
            assert_eq!((r.matched, r.changed), (vec![10, 20], vec![10]));
            assert_eq!(r.ops.len(), 1);
            let runs = crate::db::rule_runs::list(c, all, None, 10, 0)?;
            let mut thr: Vec<(i64, String, Option<i64>)> = runs
                .iter()
                .map(|x| (x.gm_thrid, x.source.clone(), x.gm_msgid))
                .collect();
            thr.sort();
            assert_eq!(
                thr,
                vec![(10, "apply".into(), None), (20, "apply".into(), None)]
            );
            assert_eq!(
                crate::db::threads::get_thread(c, 10)?.unwrap().container,
                "done"
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn rejects_invalid() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let mut r = input(" ");
            assert!(matches!(create(c, &r), Err(RuleError::Invalid(_))));
            r.name = "ok".into();
            r.actions.clear();
            assert!(matches!(create(c, &r), Err(RuleError::Invalid(_))));
            assert!(list(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
