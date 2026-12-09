//! Drafts API (v22 WP-C): `GET|PUT|DELETE /drafts/{key}`. JSON in and out; auth and the request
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
    Router::new().route("/drafts/{key}", get(read).put(write).delete(remove))
}

#[derive(Deserialize)]
struct Body {
    body: String,
    #[serde(default)]
    fields: Option<Value>,
    updated_at: i64,
}

fn key_ok(k: &str) -> AppResult<()> {
    if drafts::valid_key(k) {
        Ok(())
    } else {
        Err(AppError::bad("bad draft key"))
    }
}

async fn read(State(s): State<AppState>, Path(key): Path<String>) -> AppResult<Response> {
    key_ok(&key)?;
    let d = s.db.call(move |c| drafts::get(c, &key)).await?;
    match d {
        Some(d) => Ok(Json(out(&d)).into_response()),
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
    let d = Draft {
        key,
        body: b.body,
        fields,
        updated_at: b.updated_at,
    };
    let r = s.db.call(move |c| drafts::put(c, &d)).await?;
    Ok(match r {
        Put::Saved => StatusCode::NO_CONTENT.into_response(),
        Put::Stale(old) => (StatusCode::CONFLICT, Json(out(&old))).into_response(),
    })
}

async fn remove(State(s): State<AppState>, Path(key): Path<String>) -> AppResult<StatusCode> {
    key_ok(&key)?;
    s.db.call(move |c| drafts::delete(c, &key)).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn out(d: &Draft) -> Value {
    serde_json::json!({
        "key": d.key,
        "body": d.body,
        "fields": serde_json::from_str::<Value>(&d.fields).unwrap_or(Value::Null),
        "updated_at": d.updated_at,
    })
}
