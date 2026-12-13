//! `POST /api/v1/pair` (public): a pairing code from `/security` becomes a device token.
//! Global 1/s gate (`devices::PAIR_GATE`), codes per `db::devices`. Mock mode (the mock
//! router injects its own `Current`) accepts any code and touches nothing.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::db::{self, auth as db_auth, devices};
use crate::web::AppState;
use crate::web::auth::{api_error, now_ms};
use crate::web::mock;
use crate::web::session::{self, Current};

#[derive(Deserialize)]
pub struct PairIn {
    code: String,
    #[serde(default)]
    device: String,
}

/// Device label: trimmed, at most 64 characters, "Phone" when empty.
fn label(device: &str) -> String {
    let l: String = device
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    if l.is_empty() { "Phone".into() } else { l }
}

pub async fn pair(
    State(s): State<AppState>,
    cur: Option<Extension<Current>>,
    body: Result<Json<PairIn>, JsonRejection>,
) -> Response {
    // Production public paths carry no `Current`; only the mock router sets this one.
    if cur.is_some_and(|Extension(c)| c.id_hash == mock::SESSION_ID) {
        return Json(json!({"token": "mock", "device_id": "mock"})).into_response();
    }
    let Ok(Json(input)) = body else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Send {code, device}.",
        );
    };
    let now = now_ms();
    match s
        .db
        .call(move |c| db_auth::attempt_gate(c, devices::PAIR_GATE, now))
        .await
    {
        Ok(true) => {}
        Ok(false) => {
            return api_error(
                StatusCode::TOO_MANY_REQUESTS,
                "slow_down",
                "Wait a second and try again.",
            );
        }
        Err(e) => {
            tracing::warn!(error = %e, "pair gate failed");
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Try again.");
        }
    }
    let token = session::new_id();
    let hash = session::hash_id(&token);
    // Public id: 12 hex chars of a separate random value (never derived from the token).
    let device_id = session::new_id()[..12].to_owned();
    let name = label(&input.device);
    let id = device_id.clone();
    let res =
        s.db.call(move |c| {
            let now = db::now_unix();
            if !devices::take_pair_code(c, &input.code, now)? {
                return Ok(false);
            }
            devices::insert(c, &hash, &id, &name, now)?;
            Ok(true)
        })
        .await;
    match res {
        Ok(true) => {
            tracing::info!("device paired");
            Json(json!({"token": token, "device_id": device_id})).into_response()
        }
        Ok(false) => {
            tracing::warn!("pairing code refused");
            api_error(
                StatusCode::BAD_REQUEST,
                "bad_code",
                "That code is wrong or expired. Make a new one under Security.",
            )
        }
        Err(e) => {
            tracing::warn!(error = %e, "pairing failed");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Try again.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(label("  iPhone 17 "), "iPhone 17");
        assert_eq!(label(""), "Phone");
        assert_eq!(label("a\u{7}b"), "ab");
        assert_eq!(label(&"x".repeat(99)).len(), 64);
    }
}
