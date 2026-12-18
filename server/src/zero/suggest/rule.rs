//! The smart rule a suggestion saves: one condition per key kind, one action.

use crate::db::Container;
use crate::db::smart_rules::RuleInput;
use crate::workflow::smart::{Action, Condition, Conditions, Field, MatchMode, Op};

fn cond(field: Field, op: Op, value: String) -> Condition {
    Condition {
        field,
        header: None,
        op,
        value,
        negate: false,
    }
}

/// Condition for a key: `from:` From equals, `stack:` GroupKey equals, `list:` ListId
/// contains the id, `domain:` From ends with `@domain`. `None` for other keys.
pub fn rule_condition(key: &str) -> Option<Condition> {
    let (kind, v) = key.split_once(':')?;
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    Some(match kind {
        "from" => cond(Field::From, Op::Equals, v.to_lowercase()),
        "stack" => cond(Field::GroupKey, Op::Equals, v.to_string()),
        "list" => cond(
            Field::ListId,
            Op::Contains,
            v.trim_matches(|c| c == '<' || c == '>').to_lowercase(),
        ),
        "domain" => cond(Field::From, Op::EndsWith, format!("@{}", v.to_lowercase())),
        _ => return None,
    })
}

/// Rule for an accepted suggestion. `action` = `delete | delete_after | archive | move`;
/// `days` defaults to 7, `to` to `paper-trail`. `Err` names the bad field.
pub fn rule_input(
    key: &str,
    name: &str,
    action: &str,
    days: Option<i64>,
    to: Option<&str>,
) -> Result<RuleInput, String> {
    let c = rule_condition(key).ok_or_else(|| format!("unknown key `{key}`"))?;
    let (a, verb) = match action {
        "delete" => (Action::Delete, "Delete".to_string()),
        "delete_after" => {
            let d = days.unwrap_or(7);
            let d = u32::try_from(d)
                .ok()
                .filter(|d| (1..=3650).contains(d))
                .ok_or("days must be 1 to 3650")?;
            (
                Action::DeleteAfter { days: d },
                format!("Delete after {d} d"),
            )
        }
        "archive" => (Action::Archive, "Skip the inbox".to_string()),
        "move" => {
            let to: Container = to.unwrap_or("paper-trail").parse()?;
            (
                Action::Move { container: to },
                format!("Move to {}", crate::web::templates::label(to)),
            )
        }
        a => return Err(format!("unknown action `{a}`")),
    };
    Ok(RuleInput {
        name: format!("{verb}: {name}"),
        enabled: true,
        conditions: Conditions {
            mode: MatchMode::All,
            conditions: vec![c],
        },
        actions: vec![a],
    })
}
