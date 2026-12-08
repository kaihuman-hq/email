//! Compose uploads (v17 WP-2): `POST /uploads?name=` (raw body) and `DELETE /uploads/{id}`.
//!
//! Files wait in `outbox_attachments` (pending) until `POST /send` lists their ids in
//! `atts`. Nothing is sniffed or served back from here; the content type is only stored for
//! the MIME part, from the request header.

use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::{delete, post};
use serde::Deserialize;
use serde_json::json;
use tower_http::timeout::TimeoutLayer;

use super::AppState;
use super::attachments::safe_filename;
use super::error::{AppError, AppResult};
use crate::db::{now_unix, outbox_attachments};

/// Hard cap of one upload (the per-provider limit applies at send).
pub const MAX_UPLOAD_BYTES: usize = 40 * 1024 * 1024;
/// A 40 MB upload on a slow link outlasts the 30 s default.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(180);

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/uploads",
            post(upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route("/uploads/{id}", delete(remove))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            UPLOAD_TIMEOUT,
        ))
}

#[derive(Deserialize)]
pub struct UploadQuery {
    #[serde(default)]
    name: String,
}

/// Lower-cased `type/subtype` from the header, else `application/octet-stream`.
fn content_type(h: &HeaderMap) -> String {
    let t = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .map(|v| v.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let ok = t.split_once('/').is_some_and(|(a, b)| {
        let tok = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&c))
        };
        tok(a) && tok(b)
    });
    if ok {
        t
    } else {
        "application/octet-stream".into()
    }
}

async fn upload(
    State(s): State<AppState>,
    Query(q): Query<UploadQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<serde_json::Value>> {
    if body.is_empty() {
        return Err(AppError::bad("The file is empty."));
    }
    let name = safe_filename(&q.name);
    let ctype = content_type(&headers);
    let m =
        s.db.call(move |c| outbox_attachments::insert_pending(c, &name, &ctype, &body, now_unix()))
            .await?;
    Ok(Json(
        json!({"id": m.id, "name": m.filename, "size": m.size, "type": m.content_type}),
    ))
}

async fn remove(State(s): State<AppState>, Path(id): Path<String>) -> AppResult<StatusCode> {
    let gone =
        s.db.call(move |c| outbox_attachments::delete_pending(c, &id))
            .await?;
    if gone {
        Ok(StatusCode::OK)
    } else {
        Err(AppError::not_found("upload not found"))
    }
}
