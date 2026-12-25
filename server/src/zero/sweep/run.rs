//! Sweep actions over `&AppState` (shared by op `sweep` of `/api/v1/actions` and the desktop
//! cookie routes `POST /sweep/act`, `POST /sweep/setup`). Acts run as the `/api/v1` ops
//! (Gmail mirror rows, `triage_log` via `sweep`); the undo value holds their inverse ops, the
//! saved rule and a keep.

use serde_json::{Value, json};

use super::{Action, Batch, RuleAct, SetupIn, SetupOut, SweepAct, SweepDone, build};
use crate::db::smart_rules::{self, RuleInput};
use crate::db::{Container, now_unix, triage_log};
use crate::web::AppState;
use crate::web::api::actions::run_via;
use crate::web::api::model::Op;
use crate::web::error::AppError;
use crate::workflow::notice::Kind;
use crate::workflow::smart::{self, Condition, Conditions, Field, MatchMode};

const VIA: &str = "sweep";

fn rule_err(e: smart_rules::RuleError) -> AppError {
    match e {
        smart_rules::RuleError::Invalid(m) => AppError::bad(m),
        smart_rules::RuleError::Db(e) => AppError::from(e),
    }
}

/// The op list of one act over `ids` (not for `keep`).
fn ops_for(a: &SweepAct, ids: Vec<String>, now: i64) -> Result<Vec<Op>, AppError> {
    Ok(match a.action {
        Action::Done => vec![Op::Done { ids }],
        Action::Delete | Action::UnsubDelete => vec![Op::Trash { ids }],
        Action::DeleteAfter => vec![Op::DeleteAfter {
            ids,
            days: a.days.unwrap_or(7),
            restore: None,
        }],
        Action::Move => {
            let to = a.to.clone().unwrap_or_else(|| "feed".into());
            to.parse::<Container>().map_err(AppError::bad)?;
            vec![Op::Move {
                ids,
                to,
                always: Some(false),
            }]
        }
        Action::Snooze => vec![Op::Snooze {
            ids,
            until: a.until.unwrap_or(now + super::pure::SNOOZE_FOR),
        }],
        Action::Keep => Vec::new(),
    })
}

/// The smart rule a batch's "+ rule" saves.
fn rule_of(b: &Batch) -> Option<Result<RuleInput, String>> {
    let h = b.rule.as_ref()?;
    let (action, days, to) = match &h.action {
        RuleAct::Move { container } => ("move", None, Some(container.as_str())),
        RuleAct::Delete => ("delete", None, None),
        RuleAct::DeleteAfter { days } => ("delete_after", Some(*days), None),
        RuleAct::Archive => ("archive", None, None),
    };
    Some(crate::zero::suggest::rule_input(
        &h.key, &b.title, action, days, to,
    ))
}

/// Run `ops` in order, collecting their inverse; on a failure the collected inverse runs and
/// the error is returned.
async fn run_all(s: &AppState, ops: &[Op]) -> Result<Vec<Op>, AppError> {
    let mut undo = Vec::new();
    for op in ops {
        if let Err(e) = Box::pin(run_via(s, op, &mut undo, VIA)).await {
            for u in &undo {
                let _ = Box::pin(run_via(s, u, &mut Vec::new(), VIA)).await;
            }
            return Err(e);
        }
    }
    Ok(undo)
}

/// Act on `ids ∩ batch` (the batch is recomputed). Returns what was done and the undo value to
/// hand back to `undo` unchanged.
pub async fn act(
    s: &AppState,
    a: &SweepAct,
    me: &[String],
) -> Result<(SweepDone, Value), AppError> {
    let me_v = me.to_vec();
    let now = now_unix();
    let batch_id = a.batch.clone();
    let batch =
        s.db.call(move |c| {
            Ok(build::all(c, now, &me_v, true)?
                .into_iter()
                .find(|b| b.id == batch_id))
        })
        .await?
        .ok_or_else(|| AppError::not_found("batch not found"))?;
    if a.action == Action::Keep {
        let b = batch.clone();
        s.db.call(move |c| build::keep(c, &b, now)).await?;
        return Ok((SweepDone::default(), json!({ "keep": batch.id })));
    }
    let mut ids: Vec<String> = Vec::new();
    for i in &a.ids {
        if batch.ids.contains(i) && !ids.contains(i) {
            ids.push(i.clone());
        }
    }
    if ids.is_empty() {
        return Ok((SweepDone::default(), Value::Null));
    }
    let ops = ops_for(a, ids.clone(), now)?;
    let rule = if a.rule { rule_of(&batch) } else { None };
    let rule = rule.transpose().map_err(AppError::bad)?;
    if a.action == Action::DeleteAfter {
        // `delete_after` archives without its own log row: the decision is a Done.
        let me_v = me.to_vec();
        let nums: Vec<i64> = ids.iter().filter_map(|i| i.parse().ok()).collect();
        s.db.call(move |c| {
            for id in nums {
                triage_log::record_move(c, id, Container::Done, VIA, &me_v, now)?;
            }
            Ok(())
        })
        .await?;
    }
    if a.action == Action::UnsubDelete {
        // Once per sender, on the newest thread; when it fails nothing is deleted.
        let newest = batch.ids.iter().find(|i| ids.contains(i)).cloned();
        if let Some(id) = newest.and_then(|i| i.parse().ok())
            && let Err(e) = crate::web::compose_extra::unsub_send(s, id).await
        {
            tracing::warn!(error = %e.1, thread = id, "sweep unsubscribe failed");
            let failed = SweepDone {
                unsub_failed: true,
                ..SweepDone::default()
            };
            return Ok((failed, Value::Null));
        }
    }
    let undo_ops = run_all(s, &ops).await?;
    let mut rule_id = None;
    if let Some(input) = rule {
        let r =
            s.db.call(move |c| Ok(smart_rules::create(c, &input)))
                .await?
                .map_err(rule_err)?;
        rule_id = Some(r.id);
    }
    let undo = json!({ "ops": undo_ops, "rule_id": rule_id });
    let done = SweepDone {
        done: ids,
        rule_id,
        ..SweepDone::default()
    };
    Ok((done, undo))
}

/// Undo a sweep act: containers back, untrash, the saved rule (if any) deleted, a keep
/// dropped.
pub async fn undo(s: &AppState, undo: &Value) -> Result<(), AppError> {
    if let Some(b) = undo.get("keep").and_then(Value::as_str) {
        let b = b.to_string();
        s.db.call(move |c| build::unkeep(c, &b)).await?;
    }
    if let Some(id) = undo.get("rule_id").and_then(Value::as_i64) {
        s.db.call(move |c| smart_rules::delete(c, id)).await?;
    }
    let ops: Vec<Op> = match undo.get("ops") {
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| AppError::bad(e.to_string()))?,
        None => Vec::new(),
    };
    if ops
        .iter()
        .any(|o| matches!(o, Op::Sweep(_) | Op::SweepUndo { .. }))
    {
        return Err(AppError::bad("nested sweep op in an undo"));
    }
    run_all(s, &ops).await?;
    Ok(())
}

/// Actions of the offered notice rule of a kind (plan F3).
fn notice_actions(k: Kind) -> Vec<smart::Action> {
    use smart::Action as A;
    let records = || A::Move {
        container: Container::PaperTrail,
    };
    match k {
        Kind::Code => vec![A::Archive, A::DeleteAfter { days: 1 }],
        Kind::Shipping | Kind::Order => {
            vec![records(), A::KeepNewest, A::DeleteAfter { days: 30 }]
        }
        Kind::Ci => vec![A::KeepNewest],
        Kind::Security | Kind::Receipt | Kind::Account => vec![records()],
        Kind::Review => vec![A::Archive, A::DeleteAfter { days: 7 }],
    }
}

fn notice_rule(k: Kind) -> RuleInput {
    RuleInput {
        name: format!("Notice: {}", k.as_str()),
        enabled: true,
        conditions: Conditions {
            mode: MatchMode::All,
            conditions: vec![Condition {
                field: Field::Kind,
                header: None,
                op: smart::Op::Equals,
                value: k.as_str().into(),
                negate: false,
            }],
        },
        actions: notice_actions(k),
    }
}

/// Write the offered notice rules and the Feed / Records expiry prefs; marks setup answered.
pub async fn setup(s: &AppState, i: &SetupIn) -> Result<SetupOut, AppError> {
    let kinds: Vec<Kind> = i
        .notice_rules
        .iter()
        .map(|k| Kind::parse(k.trim()).ok_or_else(|| AppError::bad(format!("unknown kind `{k}`"))))
        .collect::<Result<_, _>>()?;
    let mut p = serde_json::Map::new();
    if let Some(d) = i.feed_expire_days {
        p.insert("feed_expire_days".into(), Value::String(d.to_string()));
    }
    if let Some(d) = i.records_expire_days {
        p.insert("records_expire_days".into(), Value::String(d.to_string()));
    }
    crate::db::prefs::validate(&p).map_err(AppError::bad)?;
    let rules =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let mut ids = Vec::new();
            for k in kinds {
                match smart_rules::create(&tx, &notice_rule(k)) {
                    Ok(r) => ids.push(r.id),
                    Err(smart_rules::RuleError::Db(e)) => return Err(e),
                    Err(smart_rules::RuleError::Invalid(m)) => return Ok(Err(m)),
                }
            }
            if !p.is_empty()
                && let Err(m) = crate::db::prefs::update(&tx, &p)
            {
                return Ok(Err(m));
            }
            tx.execute(
                "INSERT OR REPLACE INTO app_kv (key, value) VALUES (?1, '1')",
                [build::SETUP_MARKER],
            )?;
            tx.commit()?;
            Ok(Ok(ids))
        })
        .await?
        .map_err(AppError::bad)?;
    Ok(SetupOut { rules })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_notice_rule_is_valid() {
        for k in Kind::ALL {
            let r = notice_rule(k);
            assert!(smart::validate(&r.conditions, &r.actions).is_ok(), "{k:?}");
        }
    }
}
