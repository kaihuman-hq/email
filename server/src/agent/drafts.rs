//! Draft tools of the agent API: `list_drafts`, `get_draft`, `delete_draft`, `save_draft`,
//! `request_send`. Drafts are plain text, To and Cc only, From chosen here. `request_send` sets a
//! flag on the draft and nothing else: the owner opens it in the composer and sends it there.

use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::Grant;
use super::ops::Done;
use crate::config::Config;
use crate::db::DbResult;
use crate::db::agent_data::{self as data, KeyKind};
use crate::db::threads;

const MAX_RECIPIENTS: usize = 10;
const MAX_SUBJECT: usize = 200;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftRef {
    pub draft: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    #[serde(default)]
    pub draft: Option<String>,
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    pub subject: String,
    pub body: String,
    #[serde(default)]
    pub thread: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

fn err(code: &str, note: &str) -> Done {
    Done::error(json!({"error": code, "note": note}))
}

/// One plain `local@domain` address: dot-atom local part, dotted ASCII host. No display name,
/// angle brackets, quotes, comments, spaces, commas, semicolons or control characters.
pub fn plain_address(a: &str) -> bool {
    if a.len() > 254 || a != a.trim() {
        return false;
    }
    let Some((local, domain)) = a.rsplit_once('@') else {
        return false;
    };
    let atext = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~".contains(c);
    let local_ok = !local.is_empty()
        && local.len() <= 64
        && local
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(atext));
    let labels: Vec<&str> = domain.split('.').collect();
    let domain_ok = labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    local_ok && domain_ok
}

fn no_controls(s: &str, allow_newlines: bool) -> bool {
    s.chars().all(|c| {
        if allow_newlines && matches!(c, '\n' | '\r' | '\t') {
            return true;
        }
        !(c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    })
}

fn bare(a: &str) -> String {
    match (a.rfind('<'), a.rfind('>')) {
        (Some(l), Some(r)) if l < r => a[l + 1..r].trim().to_string(),
        _ => a.trim().to_string(),
    }
}

/// The identity the thread's latest messages were addressed to, else the default identity.
fn from_for(conn: &Connection, cfg: &Config, thread: Option<i64>) -> DbResult<String> {
    if let Some(t) = thread {
        let msgs = threads::thread_messages(conn, t)?;
        let hit = msgs
            .iter()
            .rev()
            .flat_map(|m| m.to_addrs.iter().chain(&m.cc_addrs))
            .find_map(|a| cfg.identity(&bare(a)).map(|i| i.email.clone()));
        if let Some(h) = hit {
            return Ok(h);
        }
    }
    Ok(cfg
        .default_identity()
        .map(|i| i.email.clone())
        .unwrap_or_default())
}

fn view(d: &data::AgentDraft, with_body: bool) -> Value {
    let f: Value = serde_json::from_str(&d.fields).unwrap_or_default();
    let mut v = json!({
        "draft": d.key,
        "to": f["to"], "cc": f["cc"], "subject": f["subject"], "from": f["from"],
        "thread": f["thread"],
        "updated_at": d.updated_at / 1000,
        "send_requested": d.send_requested_at.is_some(),
    });
    if with_body {
        v["body"] = json!(d.body);
    }
    v
}

/// The grant's own draft named by `key`, or the error answer.
fn own(conn: &Connection, grant: &Grant, key: &str) -> DbResult<Result<data::AgentDraft, Done>> {
    Ok(match data::key_kind(&grant.id, key) {
        KeyKind::Invalid => Err(err("invalid_draft", "not an agent draft id")),
        // Another grant's draft and a missing one look the same.
        KeyKind::Other => Err(err("not_found", "no such draft")),
        KeyKind::Own => match data::get(conn, &grant.id, key)? {
            Some(d) => Ok(d),
            None => Err(err("not_found", "no such draft")),
        },
    })
}

pub fn list_drafts(conn: &Connection, grant: &Grant) -> DbResult<Done> {
    let rows = data::list(conn, &grant.id)?;
    let items: Vec<Value> = rows.iter().map(|d| view(d, false)).collect();
    Ok(Done::ok(json!({"drafts": items}), items.len() as i64))
}

pub fn get_draft(conn: &Connection, grant: &Grant, a: DraftRef) -> DbResult<Done> {
    Ok(match own(conn, grant, &a.draft)? {
        Ok(d) => Done::ok(view(&d, true), 1),
        Err(e) => e,
    })
}

pub fn delete_draft(conn: &Connection, grant: &Grant, a: DraftRef) -> DbResult<Done> {
    Ok(match own(conn, grant, &a.draft)? {
        Ok(d) => {
            data::delete(conn, &grant.id, &d.key)?;
            Done::ok(json!({"deleted": d.key}), 1)
        }
        Err(e) => e,
    })
}

fn addresses(list: &[String], what: &str) -> Result<Vec<String>, Done> {
    if list.len() > MAX_RECIPIENTS {
        return Err(err("too_many_recipients", what));
    }
    for a in list {
        if !plain_address(a) {
            return Err(err(
                "invalid_address",
                "each entry must be one plain address like name@example.com",
            ));
        }
    }
    Ok(list.to_vec())
}

pub fn save_draft(
    conn: &Connection,
    cfg: &Config,
    grant: &Grant,
    a: Save,
    now: i64,
) -> DbResult<Done> {
    // Validate everything before the first write.
    if a.to.is_empty() {
        return Ok(err("invalid_address", "to needs at least one address"));
    }
    let to = match addresses(&a.to, "to") {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    let cc = match addresses(&a.cc, "cc") {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    if a.subject.chars().count() > MAX_SUBJECT || !no_controls(&a.subject, false) {
        return Ok(err(
            "invalid_subject",
            "one line, up to 200 characters, no control characters",
        ));
    }
    if a.body.len() > data::MAX_BODY || a.body.contains('\0') || !no_controls(&a.body, true) {
        return Ok(err(
            "invalid_body",
            "plain text up to 64 KB without control characters",
        ));
    }
    let thread = match a.thread.as_deref() {
        None => None,
        Some(t) => match t.parse::<i64>() {
            Ok(n) if n > 0 && t.bytes().all(|b| b.is_ascii_digit()) => Some(n),
            _ => return Ok(err("invalid_thread", "thread is a numeric id")),
        },
    };
    if let Some(t) = thread {
        // The owner's send quotes the thread's latest message: a reply may only target mail
        // the agent may see (no security mail, nothing waiting in the Screener).
        let Some(row) = data::live_thread(conn, t)? else {
            return Ok(err("not_found", "no such thread"));
        };
        if super::ops_read::thread_is_security(conn, cfg, &row)? {
            return Ok(err(
                "withheld_thread",
                "this thread holds mail the owner keeps from agents",
            ));
        }
        if row.container == "screener" {
            return Ok(err(
                "screener_thread",
                "threads in the Screener wait for the owner's decision",
            ));
        }
    }
    let existing = match a.draft.as_deref() {
        None => None,
        Some(k) => match own(conn, grant, k)? {
            Ok(d) => Some(d),
            Err(e) => return Ok(e),
        },
    };
    if existing.is_none() && data::count(conn, &grant.id)? >= data::MAX_DRAFTS {
        return Ok(err("draft_limit", "50 drafts per grant; delete one first"));
    }
    let from = from_for(conn, cfg, thread)?;
    let fields = json!({
        "to": to.join(", "),
        "cc": cc.join(", "),
        "bcc": "",
        "subject": a.subject,
        "mode": if thread.is_some() { "reply" } else { "" },
        "from": from,
        "thread": thread.map(|t| t.to_string()).unwrap_or_default(),
    })
    .to_string();
    let key = match existing {
        Some(d) => {
            data::update(conn, &grant.id, &d.key, &a.body, &fields, now)?;
            d.key
        }
        None => data::insert(conn, &grant.id, &a.body, &fields, now)?,
    };
    let d = data::get(conn, &grant.id, &key)?;
    Ok(Done::ok(
        d.map_or_else(|| json!({"draft": key}), |d| view(&d, false)),
        1,
    ))
}

pub fn request_send(conn: &Connection, grant: &Grant, a: DraftRef, now: i64) -> DbResult<Done> {
    let d = match own(conn, grant, &a.draft)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    let held = json!({"status": "held", "note": "waits for the owner", "draft": d.key});
    if d.send_requested_at.is_some() {
        return Ok(Done::ok(held, 1));
    }
    if data::pending(conn, &grant.id)? >= data::MAX_PENDING {
        return Ok(err("too_many_pending", "10 requests wait for the owner"));
    }
    if data::today(conn, &grant.id, "send", now)? >= data::SEND_DAY_MAX {
        return Ok(err("daily_limit", "30 send requests per day"));
    }
    data::flag_send(conn, &grant.id, &d.key, now)?;
    data::bump_today(conn, &grant.id, "send", now)?;
    // The bell shows it (`/notify/pending`); the push ring needs the web state and is not rung
    // from here.
    crate::db::push::add_note(
        conn,
        now,
        None,
        "Agent draft waits for you",
        &format!("{} asks you to send a draft.", grant.client_name),
    )?;
    Ok(Done::ok(held, 1))
}

#[cfg(test)]
mod tests {
    use super::plain_address;

    #[test]
    fn addresses() {
        for ok in [
            "a@b.co",
            "first.last+tag@mail.example.com",
            "x_y@a-b.example",
        ] {
            assert!(plain_address(ok), "{ok}");
        }
        for bad in [
            "",
            "a",
            "a@b",
            "a@b.c, d@e.f",
            "a@b.co;d@e.fg",
            "<x@y.zz>",
            "Name <x@y.zz>",
            "x@y.zz\r\nBcc: z@y.zz",
            "x@y.zz\n",
            "x\0@y.zz",
            "(c)x@y.zz",
            "\"a b\"@y.zz",
            " x@y.zz",
            "a@-b.zz",
            "a@b..zz",
            ".a@b.zz",
            "a..b@b.zz",
            "a@[1.2.3.4]",
            "ä@b.zz",
        ] {
            assert!(!plain_address(bad), "{bad:?}");
        }
    }
}
