//! `PUT /api/v1/device` (push settings) and `DELETE /api/v1/device` (sign this phone out).
//! The caller is the device of the Bearer token (`auth::check_api`: scope `api`); in mock
//! mode (scope `full`, the mock session) both answer 204 and touch no device row.
//! `scope` (`important` / `all`, mobile v2) is the app-wide notification scope
//! (`notify_routes::SCOPE_KEY`, the web bell's "Notify for all new mail"), also in mock mode.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::db::devices;
use crate::web::AppState;
use crate::web::auth::api_error;
use crate::web::session::{Current, SCOPE_API};
use crate::web::{mock, notify_routes};

#[derive(Deserialize)]
pub struct DeviceIn {
    apns_token: Option<String>,
    apns_env: Option<String>,
    hide_content: Option<bool>,
    scope: Option<String>,
}

/// What the caller is: a paired device (its token hash), the mock, or neither.
enum Caller {
    Device(String),
    Mock,
}

fn caller(cur: Option<Extension<Current>>) -> Option<Caller> {
    let Extension(c) = cur?;
    if c.scope == SCOPE_API {
        Some(Caller::Device(c.id_hash))
    } else if c.id_hash == mock::SESSION_ID {
        Some(Caller::Mock)
    } else {
        None
    }
}

fn unauthorized() -> Response {
    api_error(StatusCode::UNAUTHORIZED, "unauthorized", "Sign in again.")
}

fn bad(msg: &str) -> Response {
    api_error(StatusCode::BAD_REQUEST, "bad_request", msg)
}

/// APNs device tokens are hex (64 chars today); "" clears the token.
fn valid_token(t: &str) -> bool {
    t.len() <= 200 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

pub async fn put(
    State(s): State<AppState>,
    cur: Option<Extension<Current>>,
    body: Result<Json<DeviceIn>, JsonRejection>,
) -> Response {
    let Some(who) = caller(cur) else {
        return unauthorized();
    };
    let Ok(Json(input)) = body else {
        return bad("Send {apns_token?, apns_env?, hide_content?, scope?}.");
    };
    if input.apns_token.as_deref().is_some_and(|t| !valid_token(t)) {
        return bad("apns_token must be hex, at most 200 characters.");
    }
    if input
        .apns_env
        .as_deref()
        .is_some_and(|e| !matches!(e, "sandbox" | "production"))
    {
        return bad("apns_env must be sandbox or production.");
    }
    if input
        .scope
        .as_deref()
        .is_some_and(|v| !matches!(v, "important" | "all"))
    {
        return bad("scope must be important or all.");
    }
    let scope = input.scope.clone();
    let Caller::Device(hash) = who else {
        return set_scope(&s, scope).await;
    };
    let res =
        s.db.call(move |c| {
            devices::update(
                c,
                &hash,
                input.apns_token.as_deref(),
                input.apns_env.as_deref(),
                input.hide_content,
            )
        })
        .await;
    match res {
        Ok(true) => set_scope(&s, scope).await,
        Ok(false) => unauthorized(),
        Err(e) => {
            tracing::warn!(error = %e, "device update failed");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Try again.")
        }
    }
}

/// Store the notification scope when the request names one; 204.
async fn set_scope(s: &AppState, scope: Option<String>) -> Response {
    let Some(v) = scope else {
        return StatusCode::NO_CONTENT.into_response();
    };
    match s
        .db
        .call(move |c| crate::db::push::kv_set(c, notify_routes::SCOPE_KEY, &v))
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "notify scope update failed");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Try again.")
        }
    }
}

pub async fn delete(State(s): State<AppState>, cur: Option<Extension<Current>>) -> Response {
    match caller(cur) {
        None => unauthorized(),
        Some(Caller::Mock) => StatusCode::NO_CONTENT.into_response(),
        Some(Caller::Device(hash)) => match s.db.call(move |c| devices::delete(c, &hash)).await {
            Ok(_) => {
                tracing::info!("device signed out");
                StatusCode::NO_CONTENT.into_response()
            }
            Err(e) => {
                tracing::warn!(error = %e, "device delete failed");
                api_error(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Try again.")
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_check() {
        assert!(valid_token(""));
        assert!(valid_token(&"aF09".repeat(16)));
        assert!(!valid_token("xyz"));
        assert!(!valid_token(&"a".repeat(201)));
    }
}
