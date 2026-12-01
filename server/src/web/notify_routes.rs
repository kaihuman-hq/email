//! Browser notification support: `GET /notify/info?thrid=` tells the client whether a new thread
//! deserves a notification (Screener / Needs answer, newest message not mine) and returns the
//! unread badge count (Screener + Needs answer threads with unread mail).

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use super::AppState;
use super::error::AppResult;
use super::routes::my_addrs;
use crate::db::threads;

pub fn router() -> Router<AppState> {
    Router::new().route("/notify/info", get(info))
}

#[derive(Deserialize)]
pub struct InfoQuery {
    thrid: Option<i64>,
}

#[derive(Serialize, Default, Debug, PartialEq, Eq)]
pub struct Info {
    /// Worth a notification.
    pub notify: bool,
    pub from: String,
    pub subject: String,
    pub snippet: String,
    /// Threads with unread mail in Screener + Needs answer.
    pub badge: i64,
}

pub fn compute(
    c: &rusqlite::Connection,
    me: &[String],
    thrid: Option<i64>,
) -> crate::db::DbResult<Info> {
    let badge: i64 = c.query_row(
        "SELECT COUNT(*) FROM threads
         WHERE container IN ('screener','needs-answer') AND unread_count > 0 AND trashed_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    let mut out = Info {
        badge,
        ..Info::default()
    };
    let Some(id) = thrid else { return Ok(out) };
    let Some(t) = threads::get_thread(c, id)? else {
        return Ok(out);
    };
    let trashed: bool = c.query_row(
        "SELECT trashed_at IS NOT NULL FROM threads WHERE gm_thrid = ?1",
        [id],
        |r| r.get(0),
    )?;
    if trashed
        || t.unread_count == 0
        || !matches!(t.container.as_str(), "screener" | "needs-answer")
    {
        return Ok(out);
    }
    let last: Option<(String, String)> = c
        .query_row(
            "SELECT from_name, from_addr FROM messages WHERE gm_thrid = ?1
             ORDER BY received_at DESC, id DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((name, addr)) = last else {
        return Ok(out);
    };
    if me.iter().any(|m| m.eq_ignore_ascii_case(&addr)) {
        return Ok(out);
    }
    out.notify = true;
    out.from = if name.is_empty() { addr } else { name };
    out.subject = t.subject;
    out.snippet = t.snippet.chars().take(140).collect();
    Ok(out)
}

async fn info(State(s): State<AppState>, Query(q): Query<InfoQuery>) -> AppResult<Json<Info>> {
    let me = my_addrs(&s);
    let out = s.db.call(move |c| compute(c, &me, q.thrid)).await?;
    Ok(Json(out))
}
