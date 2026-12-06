//! Auth routes (round 3, WS-A): password setting (A5) and passkey ceremonies (A6).
//! Anonymous entry points are listed in `auth::is_public`; enrol sessions reach only the
//! ones in `auth::enrol_allowed`.

use axum::extract::{Extension, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Router};
use serde::Deserialize;
use tower_http::limit::RequestBodyLimitLayer;

use super::AppState;
use super::session::Current;
use crate::auth::password;
use crate::db::{self, auth as db_auth};

/// Body limit on every auth route (forms and WebAuthn JSON are small).
const BODY_LIMIT: usize = 16 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/password", post(set_password))
        .layer(RequestBodyLimitLayer::new(BODY_LIMIT))
}

/// Where a settings form returns to: the enrol page for an enrol session, else `/security`.
fn back(cur: &Current) -> &'static str {
    if cur.scope == "enrol" {
        "/auth/enrol"
    } else {
        "/security"
    }
}

/// A full session inside its step-up window, or an enrol session.
fn stepped_up(cur: &Current, now: i64) -> bool {
    cur.scope == "enrol" || (cur.scope == "full" && cur.stepup_until > now)
}

fn flash(cur: &Current, kind: &str, code: &str) -> Response {
    Redirect::to(&format!("{}?{kind}={code}", back(cur))).into_response()
}

#[derive(Deserialize)]
pub struct PasswordForm {
    password: String,
    confirm: String,
}

/// `POST /auth/password` (form `password`, `confirm`): set or change the password.
async fn set_password(
    State(state): State<AppState>,
    Extension(cur): Extension<Current>,
    Form(f): Form<PasswordForm>,
) -> Response {
    if !stepped_up(&cur, db::now_unix()) {
        return flash(&cur, "err", "stepup");
    }
    if f.password != f.confirm {
        return flash(&cur, "err", "mismatch");
    }
    if let Err(p) = password::check_policy(&f.password) {
        return flash(&cur, "err", p.code());
    }
    let Some(phc) = password::hash(f.password).await else {
        return flash(&cur, "err", "internal");
    };
    match state
        .db
        .call(move |c| db_auth::kv_set(c, "password_hash", &phc))
        .await
    {
        Ok(()) => {
            tracing::info!("password set");
            flash(&cur, "ok", "password")
        }
        Err(e) => {
            tracing::warn!(error = %e, "password store failed");
            flash(&cur, "err", "internal")
        }
    }
}
