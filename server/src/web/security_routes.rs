//! `/security` (round 3, A7): passkeys (add, rename, remove), password, sessions, token state.
//! A full-page view (it loads the `auth.js` entry); changes post back and 303 with `?ok=` / `?err=`.

use axum::extract::{Extension, Path, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use maud::{DOCTYPE, Markup, html};
use serde::Deserialize;
use tower_http::limit::RequestBodyLimitLayer;

use super::AppState;
use super::auth_templates::auth_script;
use super::error::AppResult;
use super::session::Current;
use crate::db::auth::{DeletePasskey, PasskeyRow, SessionRow};
use crate::db::{self, auth as db_auth};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/security", get(page))
        .route("/security/passkeys/{id}/rename", post(rename))
        .route("/security/passkeys/{id}/remove", post(remove))
        .layer(RequestBodyLimitLayer::new(16 * 1024))
}

fn to(kind: &str, code: &str) -> Response {
    Redirect::to(&format!("/security?{kind}={code}")).into_response()
}

#[derive(Deserialize)]
pub(super) struct Flash {
    ok: Option<String>,
    err: Option<String>,
}

#[derive(Deserialize)]
struct NameForm {
    #[serde(default)]
    name: String,
}

/// `POST /security/passkeys/{id}/rename` (form `name`, 1-64 chars after trimming).
async fn rename(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Form(f): Form<NameForm>,
) -> Response {
    let name: String = f.name.trim().chars().take(64).collect();
    if name.is_empty() {
        return to("err", "name");
    }
    match s
        .db
        .call(move |c| db_auth::rename_passkey(c, &id, &name))
        .await
    {
        Ok(true) => to("ok", "renamed"),
        Ok(false) => to("err", "notfound"),
        Err(e) => {
            tracing::warn!(error = %e, "passkey rename failed");
            to("err", "internal")
        }
    }
}

/// `POST /security/passkeys/{id}/remove`: step-up needed; the last passkey stays.
async fn remove(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    Path(id): Path<String>,
) -> Response {
    if cur.stepup_until <= db::now_unix() {
        return to("err", "stepup");
    }
    match s.db.call(move |c| db_auth::delete_passkey(c, &id)).await {
        Ok(DeletePasskey::Deleted) => {
            tracing::info!("passkey removed");
            to("ok", "removed")
        }
        Ok(DeletePasskey::Last) => to("err", "last"),
        Ok(DeletePasskey::NotFound) => to("err", "notfound"),
        Err(e) => {
            tracing::warn!(error = %e, "passkey remove failed");
            to("err", "internal")
        }
    }
}

async fn page(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    axum::extract::Query(flash): axum::extract::Query<Flash>,
) -> AppResult<impl IntoResponse> {
    let now = db::now_unix();
    let (keys, sessions, has_pw) =
        s.db.call(move |c| {
            Ok((
                db_auth::list_passkeys(c)?,
                db_auth::list_sessions(c, now)?,
                db_auth::kv_get(c, "password_hash")?.is_some(),
            ))
        })
        .await?;
    let token_on = s.cfg.auth_token().is_ok();
    Ok(view(&Model {
        keys: &keys,
        sessions: &sessions,
        has_pw,
        token_on,
        cur: &cur,
        now,
        flash: message(&flash),
    }))
}

/// `(is_error, text)` for a known flash code; anything else is ignored.
pub(super) fn message(f: &Flash) -> Option<(bool, &'static str)> {
    if let Some(c) = f.ok.as_deref() {
        return Some((
            false,
            match c {
                "password" => "Password saved.",
                "renamed" => "Passkey renamed.",
                "removed" => "Passkey removed.",
                _ => return None,
            },
        ));
    }
    let c = f.err.as_deref()?;
    Some((
        true,
        match c {
            "stepup" => "Confirm with a passkey first (or log in again), then retry.",
            "mismatch" => "The two passwords differ.",
            "short" => "The password is too short (at least 14 characters).",
            "long" => "The password is too long (at most 256 characters).",
            "name" => "Give the passkey a name.",
            "last" => "The last passkey cannot be removed.",
            "notfound" => "That passkey no longer exists.",
            _ => "Something went wrong; try again.",
        },
    ))
}

struct Model<'a> {
    keys: &'a [PasskeyRow],
    sessions: &'a [SessionRow],
    has_pw: bool,
    token_on: bool,
    cur: &'a Current,
    now: i64,
    flash: Option<(bool, &'static str)>,
}

/// `YYYY-MM-DD HH:MM` (UTC) of a unix time.
fn utc(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60
    )
}

fn view(m: &Model) -> Markup {
    let stepped = m.cur.stepup_until > m.now;
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                title { "Security" }
                link rel="icon" href="/favicon.svg" type="image/svg+xml";
                link rel="stylesheet" href=(super::asset_url("assets/app.css"));
            }
            body {
                section #security.pane-page {
                    header.pane-head {
                        a.btn href="/" { "Back" }
                        div.pane-title {
                            h1 { "Security" }
                            p.muted { "How you sign in: passkeys, a password, and your sessions." }
                        }
                    }
                    @if let Some((is_err, text)) = m.flash {
                        p.error[is_err] role="status" data-flash { (text) }
                    }
                    p data-token-state { "Token login: " strong { (if m.token_on { "on" } else { "off" }) } }
                    p data-stepup {
                        @if stepped {
                            "Changes are confirmed until " strong { (utc(m.cur.stepup_until)) } " UTC."
                        } @else if m.keys.is_empty() {
                            "Changes need a fresh login (a fresh login gives 10 minutes); log out and in again."
                        } @else {
                            "Changes need confirmation. "
                            button.btn type="button" data-auth="stepup" { "Confirm with passkey" }
                        }
                    }
                    p.error data-auth-msg hidden {}

                    h2.idh { "Passkeys" }
                    ul.idlist {
                        @for k in m.keys {
                            li.idrow data-passkey=(k.cred_id) {
                                form method="post" action={"/security/passkeys/" (k.cred_id) "/rename"} {
                                    input type="text" name="name" value=(k.name) maxlength="64" aria-label="Passkey name";
                                    " "
                                    button.btn type="submit" { "Rename" }
                                }
                                span.muted {
                                    "added " (utc(k.created))
                                    @if let Some(l) = k.last_used { ", used " (utc(l)) }
                                }
                                form method="post" action={"/security/passkeys/" (k.cred_id) "/remove"} {
                                    button.btn.btn-danger type="submit" disabled[m.keys.len() < 2]
                                        title=(if m.keys.len() < 2 { "The last passkey cannot be removed" } else { "Remove" }) { "Remove" }
                                }
                            }
                        }
                    }
                    @if m.keys.is_empty() { p.muted { "No passkey yet." } }
                    div {
                        input type="text" data-auth-name placeholder="Name (optional)" maxlength="64" aria-label="New passkey name";
                        " "
                        button.btn.btn-primary type="button" data-auth="register" { "Add a passkey" }
                    }

                    h2.idh { "Password" }
                    p.muted {
                        @if m.has_pw { "A password is set; it is asked after your passkey." } @else { "No password set; a passkey alone logs in." }
                    }
                    form method="post" action="/auth/password" {
                        label.field { span { "New password (14 characters or more)" }
                            input type="password" name="password" autocomplete="new-password" required; }
                        label.field { span { "Repeat" }
                            input type="password" name="confirm" autocomplete="new-password" required; }
                        button.btn type="submit" { (if m.has_pw { "Change password" } else { "Set password" }) }
                    }

                    h2.idh { "Sessions" }
                    ul.idlist {
                        @for se in m.sessions {
                            @let this = se.id_hash == m.cur.id_hash;
                            li.idrow data-session=(if this { "current" } else { "other" }) {
                                span {
                                    (if se.label.is_empty() { "session" } else { se.label.as_str() })
                                    @if this { " " strong { "(this session)" } }
                                }
                                span.muted { "signed in " (utc(se.created)) ", last seen " (utc(se.last_seen)) " UTC" }
                            }
                        }
                    }
                    form method="post" action="/sessions/revoke-all" {
                        button.btn.btn-danger type="submit" { "Revoke all sessions (including this one)" }
                    }
                }
                (auth_script())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::utc;

    #[test]
    fn utc_formats() {
        assert_eq!(utc(0), "1970-01-01 00:00");
        assert_eq!(utc(1_709_210_096), "2024-02-29 12:34");
    }
}
