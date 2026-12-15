//! `/security` (round 3, A7): passkeys (add, rename, remove), password, sessions, token state.
//! A full-page view (it loads the `auth.js` entry); changes post back and 303 with `?ok=` / `?err=`.
//! Paired phones (mobile WP-S2) live in [`phones`].

mod phones;
mod qr;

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
use super::templates::icon;
use crate::db::auth::{DeletePasskey, PasskeyRow, SessionRow};
use crate::db::devices::{self, DeviceRow};
use crate::db::{self, auth as db_auth};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/security", get(page))
        .route("/security/passkeys/{id}/rename", post(rename))
        .route("/security/passkeys/{id}/remove", post(remove))
        .route("/security/devices/pair", post(phones::pair))
        .route("/security/devices/{id}/revoke", post(phones::revoke))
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
    render(&s, &cur, &flash, None).await
}

/// The page; `pair` = a pairing code just made (shown on this response only).
async fn render(
    s: &AppState,
    cur: &Current,
    flash: &Flash,
    pair: Option<&phones::Shown>,
) -> AppResult<Markup> {
    let now = db::now_unix();
    let (keys, sessions, has_pw, phones) =
        s.db.call(move |c| {
            Ok((
                db_auth::list_passkeys(c)?,
                db_auth::list_sessions(c, now)?,
                db_auth::kv_get(c, "password_hash")?.is_some(),
                devices::list(c, now)?,
            ))
        })
        .await?;
    let token_on = s.cfg.auth_token().is_ok();
    Ok(view(&Model {
        keys: &keys,
        sessions: &sessions,
        devices: &phones,
        pair,
        base_url: &s.cfg.server.base_url,
        has_pw,
        token_on,
        cur,
        now,
        flash: message(flash),
        flash_stepup: flash.err.as_deref() == Some("stepup"),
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
                "device-revoked" => "Phone removed. It is signed out.",
                _ => return None,
            },
        ));
    }
    let c = f.err.as_deref()?;
    Some((
        true,
        match c {
            "stepup" => "That change needs a recent confirmation. Confirm below, then try again.",
            "mismatch" => "The two passwords differ.",
            "short" => "The password is too short (at least 14 characters).",
            "long" => "The password is too long (at most 256 characters).",
            "name" => "Give the passkey a name.",
            "last" => "The last passkey cannot be removed.",
            "notfound" => "That passkey no longer exists.",
            "device-gone" => "That phone is no longer paired.",
            _ => "Something went wrong; try again.",
        },
    ))
}

struct Model<'a> {
    keys: &'a [PasskeyRow],
    sessions: &'a [SessionRow],
    devices: &'a [DeviceRow],
    /// A pairing code made by this request (`POST /security/devices/pair`).
    pair: Option<&'a phones::Shown>,
    base_url: &'a str,
    has_pw: bool,
    token_on: bool,
    cur: &'a Current,
    now: i64,
    flash: Option<(bool, &'static str)>,
    /// The last change was refused for want of a step-up: highlight the confirm box.
    flash_stepup: bool,
}

/// `YYYY-MM-DD HH:MM` (UTC) of a unix time.
pub(super) fn utc(ts: i64) -> String {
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

/// Readable sign-in method of a session (`label` as written by the login routes).
fn method(label: &str) -> &str {
    match label {
        "passkey+password" => "Passkey + password",
        "passkey" => "Passkey",
        "token" => "Access token",
        "enrol" => "Enrolment",
        "" => "Session",
        other => other,
    }
}

/// Step-up state of this session: changes allowed, need a passkey, or need a fresh login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stepup {
    Open,
    Locked,
    Fresh,
}

impl Stepup {
    fn of(m: &Model) -> Self {
        if m.cur.stepup_until > m.now {
            Self::Open
        } else if m.keys.is_empty() {
            Self::Fresh
        } else {
            Self::Locked
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Locked => "locked",
            Self::Fresh => "fresh",
        }
    }
}

fn card_head(title: &str, count: Option<usize>, sub: &str) -> Markup {
    html! {
        div.sec-head {
            h2 { (title) @if let Some(n) = count { span.sec-count { (n) } } }
            p.muted { (sub) }
        }
    }
}

fn status(m: &Model, st: Stepup) -> Markup {
    html! {
        section.sec-card data-section="status" {
            (card_head("Sign-in", None, "What can sign you in, and whether changes are unlocked."))
            ul.sec-facts {
                li data-fact="passkeys" {
                    span.sec-ico { (icon("key")) }
                    span.sec-lbl { "Passkeys" }
                    span.sec-val {
                        @match m.keys.len() { 0 => "None yet", 1 => "1 registered", n => (format!("{n} registered")) }
                    }
                }
                li data-fact="password" {
                    span.sec-ico { (icon("lock")) }
                    span.sec-lbl { "Password" }
                    span.sec-val { @if m.has_pw { "Set" } @else { "Not set" } }
                }
                li data-token-state=(if m.token_on { "on" } else { "off" }) {
                    span.sec-ico { (icon("shield")) }
                    span.sec-lbl { "Token login" }
                    span.sec-val {
                        @if m.token_on { span.sec-dot.on {} "On" } @else { span.sec-dot {} "Off" }
                    }
                }
            }
            div.sec-stepup data-stepup=(st.as_str()) data-attn[m.flash_stepup] {
                @match st {
                    Stepup::Open => {
                        span.sec-ico { (icon("unlock")) }
                        div.sec-main {
                            strong { "Changes unlocked" }
                            span.muted { "Changes are confirmed until " (utc(m.cur.stepup_until)) " UTC." }
                        }
                    }
                    Stepup::Locked => {
                        span.sec-ico { (icon("lock")) }
                        div.sec-main {
                            strong { "Changes are locked" }
                            span.muted { "Removing a passkey, changing the password or pairing a phone needs a passkey confirmation (valid 10 minutes)." }
                        }
                        button.btn.btn-primary type="button" data-auth="stepup" { (icon("key")) "Confirm with passkey" }
                    }
                    Stepup::Fresh => {
                        span.sec-ico { (icon("lock")) }
                        div.sec-main {
                            strong { "Changes need a fresh login" }
                            span.muted { "With no passkey yet, the 10 minutes after a login allow changes. Log out and sign in again." }
                        }
                        form method="post" action="/logout" { button.btn type="submit" { (icon("out")) "Log out" } }
                    }
                }
            }
            p.error.sec-msg data-auth-msg hidden {}
        }
    }
}

fn passkeys(m: &Model) -> Markup {
    let last = m.keys.len() < 2;
    html! {
        section.sec-card data-section="passkeys" {
            (card_head("Passkeys", Some(m.keys.len()), "Touch ID, Face ID, Windows Hello or a security key; nothing to type."))
            @if m.keys.is_empty() {
                div.sec-empty { span.sec-ico { (icon("key")) } p { "No passkey yet. Add one to sign in without the access token." } }
            } @else {
                ul.sec-list {
                    @for k in m.keys {
                        li.sec-row data-passkey=(k.cred_id) {
                            span.sec-ico { (icon("key")) }
                            div.sec-main {
                                strong.sec-name { (k.name) }
                                span.muted {
                                    "Added " (utc(k.created)) " UTC · "
                                    @if let Some(l) = k.last_used { "last used " (utc(l)) " UTC" } @else { "never used" }
                                }
                            }
                            div.sec-acts {
                                details.sec-rename {
                                    summary.btn.btn-ghost.btn-sm { "Rename" }
                                    form.sec-pop method="post" action={"/security/passkeys/" (k.cred_id) "/rename"} {
                                        input.sec-input type="text" name="name" value=(k.name) maxlength="64" required aria-label="Passkey name";
                                        button.btn.btn-sm.btn-primary type="submit" { "Save" }
                                    }
                                }
                                form method="post" action={"/security/passkeys/" (k.cred_id) "/remove"} {
                                    button.btn.btn-sm.btn-danger type="submit" disabled[last]
                                        title=(if last { "The last passkey cannot be removed" } else { "Remove this passkey" }) { "Remove" }
                                }
                            }
                        }
                    }
                }
            }
            div.sec-add {
                label.sec-field {
                    span { "New passkey name" }
                    input.sec-input type="text" data-auth-name placeholder="e.g. Work laptop (optional)" maxlength="64" aria-label="New passkey name";
                }
                button.btn.btn-primary type="button" data-auth="register" { (icon("key")) "Add a passkey" }
            }
            p.error.sec-msg data-auth-msg hidden {}
        }
    }
}

fn password(m: &Model) -> Markup {
    html! {
        section.sec-card data-section="password" {
            (card_head("Password", None, if m.has_pw {
                "A password is set; it is asked after your passkey."
            } else {
                "No password set; a passkey alone logs in."
            }))
            form.sec-form method="post" action="/auth/password" {
                div.sec-fields {
                    label.sec-field { span { "New password" }
                        input.sec-input type="password" name="password" autocomplete="new-password" required;
                        small.muted { "14 characters or more" } }
                    label.sec-field { span { "Repeat" }
                        input.sec-input type="password" name="confirm" autocomplete="new-password" required; }
                }
                button.btn type="submit" { (if m.has_pw { "Change password" } else { "Set password" }) }
            }
        }
    }
}

fn sessions(m: &Model) -> Markup {
    html! {
        section.sec-card data-section="sessions" {
            (card_head("Sessions", Some(m.sessions.len()), "Browsers signed in to this mail, by how they signed in."))
            ul.sec-list {
                @for se in m.sessions {
                    @let this = se.id_hash == m.cur.id_hash;
                    li.sec-row.current[this] data-session=(if this { "current" } else { "other" }) {
                        span.sec-ico { (icon("device")) }
                        div.sec-main {
                            strong { (method(&se.label)) @if this { " " span.chip { "This session" } } }
                            span.muted { "Signed in " (utc(se.created)) " · last seen " (utc(se.last_seen)) " UTC" }
                        }
                    }
                }
            }
            div.sec-danger {
                div.sec-main {
                    strong { "Sign out everywhere" }
                    span.muted { "Ends every browser session, this one included. Paired phones stay signed in (remove them under Phones)." }
                }
                form method="post" action="/sessions/revoke-all" {
                    button.btn.btn-danger type="submit" { "Revoke all sessions" }
                }
            }
        }
    }
}

fn view(m: &Model) -> Markup {
    let st = Stepup::of(m);
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                title { "Security" }
                link rel="icon" href="/favicon.svg" type="image/svg+xml";
                script src="/theme-init.js" {}
                link rel="stylesheet" href=(super::asset_url("assets/app.css"));
            }
            body.sec-body {
                main #security.pane-page.sec {
                    header.pane-head {
                        a.btn.btn-ghost.btn-icon.back href="/" aria-label="Back to mail" title="Back to mail" { (icon("back")) }
                        div.pane-title {
                            h1 { "Security" }
                            p.muted { "How you sign in: passkeys, a password, your sessions and phones." }
                        }
                    }
                    @if let Some((is_err, text)) = m.flash {
                        div.sec-flash.err[is_err] role="status" data-flash {
                            (icon(if is_err { "x-circle" } else { "check-circle" }))
                            span { (text) }
                        }
                    }
                    p.muted.sec-agents-link { a href="/security/agents" { "Agent access" } ": clients, tokens and the log of what agents did. " a href="/security/agents/help" { "How to use it" } "." }
                    (status(m, st))
                    (passkeys(m))
                    (password(m))
                    (sessions(m))
                    (phones::card(m))
                }
                (auth_script())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cur(stepup_until: i64) -> Current {
        Current {
            id_hash: "me".into(),
            scope: "full".into(),
            stepup_until,
            created: 0,
        }
    }

    fn key(id: &str) -> PasskeyRow {
        PasskeyRow {
            cred_id: id.into(),
            public_key: vec![],
            alg: -7,
            sign_count: 0,
            name: format!("key {id}"),
            created: 0,
            last_used: None,
        }
    }

    fn session(id: &str, label: &str) -> SessionRow {
        SessionRow {
            id_hash: id.into(),
            created: 0,
            last_seen: 0,
            expires: 1,
            label: label.into(),
            stepup_until: 0,
            scope: "full".into(),
        }
    }

    fn render(keys: &[PasskeyRow], stepup_until: i64, flash_stepup: bool) -> String {
        let c = cur(stepup_until);
        let sessions = [session("me", "passkey"), session("x", "token")];
        view(&Model {
            keys,
            sessions: &sessions,
            devices: &[],
            pair: None,
            base_url: "https://mail.test",
            has_pw: false,
            token_on: true,
            cur: &c,
            now: 100,
            flash: None,
            flash_stepup,
        })
        .into_string()
    }

    #[test]
    fn utc_formats() {
        assert_eq!(utc(0), "1970-01-01 00:00");
        assert_eq!(utc(1_709_210_096), "2024-02-29 12:34");
    }

    #[test]
    fn page_has_four_cards_and_a_back_link() {
        let b = render(&[key("a"), key("b")], 0, false);
        for s in ["status", "passkeys", "password", "sessions", "phones"] {
            assert!(b.contains(&format!(r#"data-section="{s}""#)), "{s}: {b}");
        }
        assert!(b.contains(r#"href="/" aria-label="Back to mail""#), "{b}");
        assert!(b.contains("/theme-init.js"), "{b}");
        assert!(
            b.contains(r#"<span class="chip">This session</span>"#),
            "{b}"
        );
        assert!(b.contains("Access token"), "{b}");
        assert!(b.contains(r#"data-token-state="on""#), "{b}");
    }

    #[test]
    fn stepup_states() {
        let locked = render(&[key("a")], 0, true);
        assert!(
            locked.contains(r#"data-stepup="locked" data-attn"#),
            "{locked}"
        );
        assert!(locked.contains(r#"data-auth="stepup""#));
        let open = render(&[key("a")], 500, false);
        assert!(open.contains(r#"data-stepup="open""#), "{open}");
        assert!(!open.contains(r#"data-auth="stepup""#));
        let fresh = render(&[], 0, false);
        assert!(fresh.contains(r#"data-stepup="fresh""#), "{fresh}");
        assert!(fresh.contains("No passkey yet"), "{fresh}");
    }

    #[test]
    fn rename_sits_in_a_disclosure_and_last_key_cannot_go() {
        let b = render(&[key("a")], 500, false);
        assert!(b.contains(r#"<details class="sec-rename">"#), "{b}");
        assert!(b.contains("disabled"), "{b}");
        assert_eq!(method("passkey+password"), "Passkey + password");
        assert_eq!(method("odd"), "odd");
    }
}
