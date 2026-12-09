//! Drafts API (v22 WP-C, fix WP-2: `rev`, held uploads): `GET /drafts` (new-message list), `GET|PUT|DELETE /drafts/{key}`. JSON in and out; auth and the request
//! guard apply as on every route. See `docs/workflow-api.md`, "Drafts".

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::Value;

use super::AppState;
use super::error::{AppError, AppResult};
use crate::db::drafts::{self, Draft, Put};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/drafts", get(list))
        .route("/drafts/{key}", get(read).put(write).delete(remove))
}

#[derive(Deserialize)]
struct Body {
    body: String,
    #[serde(default)]
    fields: Option<Value>,
    updated_at: i64,
    /// Revision the edit started from (fix WP-2); absent = compare `updated_at`.
    #[serde(default)]
    rev: Option<i64>,
}

fn key_ok(k: &str) -> AppResult<()> {
    if drafts::valid_key(k) {
        Ok(())
    } else {
        Err(AppError::bad("bad draft key"))
    }
}

/// Drafts of new messages (`new`, `new:<id>`), newest first, for a list in the browser.
async fn list(State(s): State<AppState>) -> AppResult<Response> {
    let rows = s.db.call(|c| drafts::list_new(c)).await?;
    Ok(Json(rows).into_response())
}

async fn read(State(s): State<AppState>, Path(key): Path<String>) -> AppResult<Response> {
    key_ok(&key)?;
    let d =
        s.db.call(move |c| {
            let Some(d) = drafts::get(c, &key)? else {
                return Ok(None);
            };
            let ids = drafts::att_ids(&serde_json::from_str(&d.fields).unwrap_or(Value::Null));
            let files = drafts::files(c, &key, &ids)?;
            Ok(Some((d, files)))
        })
        .await?;
    match d {
        Some((d, files)) => {
            let mut v = out(&d);
            v["atts"] = files
                .iter()
                .map(|m| serde_json::json!({"id": m.id, "name": m.filename, "size": m.size, "type": m.content_type}))
                .collect();
            Ok(Json(v).into_response())
        }
        // No draft is an ordinary answer, not an error (v23 C6: a 404 logged a console error on
        // every thread and composer open).
        None => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}

async fn write(
    State(s): State<AppState>,
    Path(key): Path<String>,
    Json(b): Json<Body>,
) -> AppResult<Response> {
    key_ok(&key)?;
    let fields = match b.fields {
        None => "{}".to_string(),
        Some(v @ Value::Object(_)) => v.to_string(),
        Some(_) => return Err(AppError::bad("fields must be an object")),
    };
    if b.body.len() + fields.len() > drafts::MAX_BYTES {
        return Err(AppError(
            StatusCode::PAYLOAD_TOO_LARGE,
            "draft too large".into(),
        ));
    }
    let atts = drafts::att_ids(&serde_json::from_str(&fields).unwrap_or(Value::Null));
    let d = Draft {
        key,
        body: b.body,
        fields,
        updated_at: b.updated_at,
        rev: 0,
    };
    let base = b.rev;
    let r =
        s.db.call(move |c| drafts::put(c, &d, base, &atts, crate::db::now_unix()))
            .await?;
    wake(&s);
    Ok(match r {
        Put::Saved(rev) => Json(serde_json::json!({ "rev": rev })).into_response(),
        Put::Stale(old) => (StatusCode::CONFLICT, Json(out(&old))).into_response(),
    })
}

async fn remove(State(s): State<AppState>, Path(key): Path<String>) -> AppResult<StatusCode> {
    key_ok(&key)?;
    s.db.call(move |c| drafts::delete(c, &key)).await?;
    wake(&s);
    Ok(StatusCode::NO_CONTENT)
}

/// Tell the IMAP worker a draft changed: it leaves IDLE and plans the Gmail copy (written once
/// the draft has been quiet). A full channel or a stopped worker is harmless.
fn wake(s: &AppState) {
    let _ = s.imap_tx.try_send(crate::imap::ImapCommand::Wake);
}

fn out(d: &Draft) -> Value {
    serde_json::json!({
        "key": d.key,
        "body": d.body,
        "fields": serde_json::from_str::<Value>(&d.fields).unwrap_or(Value::Null),
        "updated_at": d.updated_at,
        "rev": d.rev,
    })
}
