//! Shared conversion of stored rows into the API shapes, plus the API error type.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use super::model::{
    Count, Counts, Dev, ErrorBody, ErrorDetail, Item, RowInvite, Stack, StackRef, State, Thread,
    Tile, Who,
};
use crate::db::DbResult;
use crate::db::threads::ThreadRow;
use crate::db::{Container, thread_state, threads};
use crate::web::error::AppError;
use crate::web::routes::{fill_sender_counts, row_meta};
use crate::web::templates::{self, RowMeta, devmail, services};
use crate::workflow::stack_group::{Cand, Slot, group};

/// Error answered as `{"error":{"code","message"}}`.
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub &'static str, pub String);

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn bad(code: &'static str, msg: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, code, msg.into())
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self(StatusCode::NOT_FOUND, "not_found", msg.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            error: ErrorDetail {
                code: self.1.to_string(),
                message: self.2,
            },
        };
        (self.0, Json(body)).into_response()
    }
}

impl From<AppError> for ApiError {
    fn from(e: AppError) -> Self {
        let code = match e.0.as_u16() {
            400 => "bad_request",
            401 => "unauthorized",
            404 => "not_found",
            409 => "conflict",
            429 => "rate_limited",
            503 => "unavailable",
            _ => "error",
        };
        Self(e.0, code, e.1)
    }
}

impl From<crate::db::DbError> for ApiError {
    fn from(e: crate::db::DbError) -> Self {
        AppError::from(e).into()
    }
}

/// Container name as the API shows it: anything that is not a container (`todo`) is `done`.
pub fn container_name(raw: &str) -> String {
    Container::ALL
        .iter()
        .find(|c| c.as_str() == raw)
        .map_or("done", |c| c.as_str())
        .to_string()
}

pub fn tile(name: &str, addr: &str, mine: bool, sender_count: i64) -> Tile {
    let ring = if mine {
        "me"
    } else {
        match templates::activity_class(sender_count) {
            "act-hi" => "hi",
            "act-mid" => "mid",
            _ => "lo",
        }
    };
    match services::by_addr(addr) {
        Some(s) => Tile {
            text: s.glyph.to_string(),
            hue: None,
            svc: (!s.slug.is_empty()).then(|| s.slug.to_string()),
            ring: ring.into(),
        },
        None => Tile {
            text: templates::initial(if name.is_empty() { addr } else { name }),
            hue: Some(templates::hue(addr)),
            svc: None,
            ring: ring.into(),
        },
    }
}

pub fn who(name: &str, addr: &str, mine: bool, sender_count: i64) -> Who {
    Who {
        name: if name.trim().is_empty() {
            addr.split('@').next().unwrap_or(addr).to_string()
        } else {
            name.trim().to_string()
        },
        addr: addr.to_string(),
        mine,
        tile: Some(tile(name, addr, mine, sender_count)),
    }
}

pub fn state_of(c: &rusqlite::Connection, id: i64) -> DbResult<State> {
    let st = thread_state::get(c, id)?.unwrap_or_default();
    Ok(State {
        todo: st.todo,
        aside: st.pinned,
        snoozed_until: st.snoozed_until,
        muted: st.muted,
        remind_at: st.remind_at,
        delete_on: delete_on(c, id)?,
    })
}

/// `YYYY-MM-DD` of the earliest valid `Delete/<date>` label of a thread.
pub fn delete_on(c: &rusqlite::Connection, id: i64) -> DbResult<Option<String>> {
    use crate::workflow::delete_after as da;
    let mut st = c.prepare_cached(
        "SELECT label FROM thread_labels WHERE gm_thrid = ?1 AND label LIKE 'Delete/%'",
    )?;
    let labels = st
        .query_map([id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(labels
        .iter()
        .filter_map(|l| Some((da::parse(l)?, da::date_of(l)?)))
        .min()
        .map(|(_, d)| d))
}

/// One list row as a [`Thread`]. `excerpt` is already HTML (`<mark>` inside).
pub fn thread(
    c: &rusqlite::Connection,
    t: &ThreadRow,
    m: &RowMeta,
    excerpt: Option<String>,
) -> DbResult<Thread> {
    Ok(Thread {
        id: t.gm_thrid.to_string(),
        subject: t.subject.clone(),
        snippet: t.snippet.clone(),
        at: t.last_message_at,
        unread: t.unread_count > 0,
        n: m.messages,
        container: container_name(&t.container),
        from: who(&m.from_name, &m.from_addr, m.mine, m.sender_count),
        att: m.attachments,
        needs: m.needs_action,
        labels: m.labels.clone(),
        state: state_of(c, t.gm_thrid)?,
        stack: m.group.as_ref().map(|g| StackRef {
            key: g.key.clone(),
            title: g.title.clone(),
        }),
        excerpt,
        projects: m.projects.clone(),
        to: Vec::new(),
        dev: dev_of(t, m),
        category: m.category.map(|c| c.category.id().to_string()),
        warn: m.warn.clone(),
        invite: m.invite.as_ref().map(invite_of),
    })
}

/// Desktop's dev row details (`templates::devmail`), for GitHub / npm / crates.io senders.
pub fn dev_of(t: &ThreadRow, m: &RowMeta) -> Option<Dev> {
    let d = devmail::parse(&m.from_addr, &t.subject, &t.snippet)?;
    Some(Dev {
        source: d.source.as_str().into(),
        repo: d.repo,
        kind: d.kind.as_str().into(),
        status: d.status.as_str().into(),
        reference: d.reference,
        title: d.title,
        needs: d.needs.map(Into::into),
        status_label: d.status_label.map(Into::into),
    })
}

fn invite_of(i: &templates::RowInvite) -> RowInvite {
    use crate::ics::PartStat;
    RowInvite {
        kind: i.kind.as_str().into(),
        when: (!i.when_text.is_empty()).then(|| i.when_text.clone()),
        answer: i.reply.or(i.rsvp).map(|p| {
            match p {
                PartStat::Accepted => "yes",
                PartStat::Tentative => "maybe",
                PartStat::Declined => "no",
            }
            .into()
        }),
    }
}

/// Recipients of a sent message as [`Who`]s: parsed, deduplicated, my own addresses left out
/// unless nobody else is on it (a note to self).
pub fn recipients(raw: &[String], me: &[String]) -> Vec<Who> {
    let mut seen = std::collections::HashSet::new();
    let all: Vec<(String, String)> = raw
        .iter()
        .filter_map(|a| crate::db::contacts::parse_addr(a))
        .filter(|(_, addr)| seen.insert(addr.clone()))
        .collect();
    let is_me = |a: &str| me.iter().any(|m| m.eq_ignore_ascii_case(a));
    let others: Vec<_> = all.iter().filter(|(_, a)| !is_me(a)).cloned().collect();
    let pick = if others.is_empty() { all } else { others };
    pick.into_iter()
        .map(|(name, addr)| {
            let mine = is_me(&addr);
            who(&name, &addr, mine, 0)
        })
        .collect()
}

/// Rows with their row metadata and sender counts (one batch).
pub fn load_rows(
    c: &rusqlite::Connection,
    me: &[String],
    list: Vec<ThreadRow>,
) -> DbResult<Vec<(ThreadRow, RowMeta)>> {
    let mut rows = list
        .into_iter()
        .map(|t| {
            let m = row_meta(c, me, t.gm_thrid)?;
            Ok((t, m))
        })
        .collect::<DbResult<Vec<_>>>()?;
    fill_sender_counts(c, me, &mut rows)?;
    Ok(rows)
}

/// List entries; with `stacked`, rows sharing a stack key (two or more) become a [`Stack`].
pub fn items(
    c: &rusqlite::Connection,
    rows: &[(ThreadRow, RowMeta)],
    stacked: bool,
) -> DbResult<Vec<Item>> {
    let one = |i: usize| -> DbResult<Thread> { thread(c, &rows[i].0, &rows[i].1, None) };
    if !stacked {
        return (0..rows.len()).map(|i| Ok(Item::Thread(one(i)?))).collect();
    }
    let cands: Vec<Cand> = rows
        .iter()
        .map(|(t, m)| Cand {
            key: m.group.as_ref().map(|g| g.key.clone()),
            needs: m.needs_action,
            ts: t.last_message_at,
        })
        .collect();
    let mut out = Vec::new();
    for slot in group(&cands) {
        match slot {
            Slot::One(i) => out.push(Item::Thread(one(i)?)),
            Slot::Stack(key, ms) => {
                let newest = ms
                    .iter()
                    .copied()
                    .max_by_key(|&j| (rows[j].0.last_message_at, std::cmp::Reverse(j)))
                    .unwrap_or(ms[0]);
                let g = rows[newest].1.group.clone();
                out.push(Item::Stack(Stack {
                    key,
                    title: g.as_ref().map(|g| g.title.clone()).unwrap_or_default(),
                    kind: g.map(|g| g.kind).unwrap_or_default(),
                    n: ms.len() as i64,
                    unread: ms.iter().filter(|&&j| rows[j].0.unread_count > 0).count() as i64,
                    at: rows[newest].0.last_message_at,
                    newest: one(newest)?,
                }));
            }
        }
    }
    Ok(out)
}

/// Totals per view for the sidebar-like `counts` object.
pub fn counts(c: &rusqlite::Connection) -> DbResult<Counts> {
    let mut out = Counts::new();
    for (cont, total, unread) in threads::container_counts_unread(c)? {
        out.insert(cont.as_str().into(), Count { total, unread });
    }
    let (total, unread) = thread_state::todo_counts(c)?;
    out.insert("todos".into(), Count { total, unread });
    let (t, u): (i64, i64) = c.query_row(
        "SELECT COUNT(*), COALESCE(SUM(unread_count > 0), 0) FROM threads
         WHERE pinned = 1 AND trashed_at IS NULL",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    out.insert(
        "set-aside".into(),
        Count {
            total: t,
            unread: u,
        },
    );
    let (t, u): (i64, i64) = c.query_row(
        "SELECT COUNT(*), COALESCE(SUM(unread_count > 0), 0) FROM threads
         WHERE snoozed_until IS NOT NULL AND trashed_at IS NULL",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    out.insert(
        "snoozed".into(),
        Count {
            total: t,
            unread: u,
        },
    );
    Ok(out)
}
