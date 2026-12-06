//! Auth routes (round 3, WS-A): password setting (A5), passkey ceremonies (A6) and the
//! break-glass enrolment `/auth/enrol` (A9, D12).
//! Anonymous entry points are listed in `auth::is_public`; enrol sessions reach only the
//! ones in `auth::enrol_allowed`.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axum::extract::{Extension, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::limit::RequestBodyLimitLayer;

use super::AppState;
use super::auth::{login_failed, now_ms, token_matches};
use super::auth_templates::{self, ENROL_FAILED, EnrolSession, LOGIN_FAILED};
use super::security_routes::{Flash, message};
use super::session::{self, Current};
use crate::auth::challenge;
use crate::auth::passkey::{self, Assertion, Rp, Stored};
use crate::auth::password;
use crate::db::{self, auth as db_auth};
use crate::push::{b64url_decode, b64url_encode};

/// Body limit on every auth route (forms and WebAuthn JSON are small).
const BODY_LIMIT: usize = 16 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/password", post(set_password))
        .route("/auth/password/login", post(password_login))
        .route("/auth/passkey/register/start", post(register_start))
        .route("/auth/passkey/register/finish", post(register_finish))
        .route("/auth/passkey/login/start", post(login_start))
        .route("/auth/passkey/login/finish", post(login_finish))
        .route("/auth/stepup/start", post(stepup_start))
        .route("/auth/stepup/finish", post(stepup_finish))
        .route("/auth/enrol", get(enrol_page).post(enrol_submit))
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

// ---------------------------------------------------------------- passkeys (A6)

/// Life of a challenge and of a pre-auth ticket.
const CEREMONY_SECS: i64 = 300;
/// Browser-side ceremony timeout (ms).
const TIMEOUT_MS: i64 = 300_000;
const PRE_PLAIN: &str = "mail_pre";
const PRE_HOST: &str = "__Host-mail_pre";

fn json_err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn internal(what: &str, e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "{what} failed");
    json_err(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
}

fn random_b64(n: usize) -> String {
    let mut b = vec![0u8; n];
    // SystemRandom only fails when the OS has no randomness at all.
    SystemRandom::new()
        .fill(&mut b)
        .expect("system randomness unavailable");
    b64url_encode(&b)
}

fn rp(state: &AppState) -> Option<Rp> {
    Rp::from_base_url(&state.cfg.server.base_url)
}

/// A fresh stateless challenge for `purpose`, bound to `binding` (session `id_hash` for
/// `reg` / `stepup`, empty for `login`). Nothing is stored.
fn new_challenge(purpose: &str, binding: &str) -> String {
    challenge::issue(purpose, binding, db::now_unix() + CEREMONY_SECS)
}

/// The challenge a clientDataJSON claims, when its MAC, purpose, binding and expiry check
/// out. Not yet used up: call [`consume`] once the ceremony verified.
fn open_challenge(
    client_data: &[u8],
    purpose: &str,
    binding: &str,
) -> Option<(String, challenge::Opened)> {
    let chal = passkey::client_challenge(client_data).ok()?;
    let opened = challenge::open(&chal, purpose, binding, db::now_unix())?;
    Some((chal, opened))
}

/// Mark a verified challenge used (single use). False on replay, a full mark table or a
/// DB error.
async fn consume(state: &AppState, opened: challenge::Opened) -> bool {
    let r = state
        .db
        .call(move |c| {
            db_auth::mark_challenge_used(c, &opened.nonce, opened.expires, db::now_unix())
        })
        .await;
    match r {
        Ok(db_auth::ChallengeMark::Fresh) => true,
        Ok(db_auth::ChallengeMark::Replay) => {
            tracing::warn!("passkey challenge replayed");
            false
        }
        Ok(db_auth::ChallengeMark::Full) => {
            tracing::warn!("used-challenge table full; ceremony refused");
            false
        }
        Err(e) => {
            tracing::warn!(error = %e, "challenge mark failed");
            false
        }
    }
}

/// The WebAuthn user handle (16 random bytes), created on first use.
fn user_handle(conn: &rusqlite::Connection) -> db::DbResult<String> {
    if let Some(h) = db_auth::kv_get(conn, "user_handle")? {
        return Ok(h);
    }
    let h = random_b64(16);
    db_auth::kv_set(conn, "user_handle", &h)?;
    Ok(h)
}

fn assert_options(rp: &Rp, challenge: &str) -> Value {
    json!({
        "challenge": challenge,
        "rpId": rp.id,
        "allowCredentials": [],
        "userVerification": "required",
        "timeout": TIMEOUT_MS,
    })
}

/// Guard for adding a passkey: https (or loopback), step-up or enrol session.
/// `Err` = the reason for a 403 `{"error":…}`.
fn may_register(state: &AppState, cur: &Current) -> Result<Rp, &'static str> {
    if !passkey::register_allowed(&state.cfg.server.base_url) {
        return Err("https required");
    }
    if !stepped_up(cur, db::now_unix()) {
        return Err("stepup");
    }
    rp(state).ok_or("bad base_url")
}

/// `POST /auth/passkey/register/start`: `PublicKeyCredentialCreationOptions` (b64url binaries).
async fn register_start(
    State(state): State<AppState>,
    Extension(cur): Extension<Current>,
) -> Response {
    let rp = match may_register(&state, &cur) {
        Ok(rp) => rp,
        Err(why) => return json_err(StatusCode::FORBIDDEN, why),
    };
    let chal = new_challenge("reg", &cur.id_hash);
    let r = state
        .db
        .call(|c| Ok((user_handle(c)?, db_auth::list_passkeys(c)?)))
        .await;
    let (handle, keys) = match r {
        Ok(v) => v,
        Err(e) => return internal("passkey list", e),
    };
    let exclude: Vec<Value> = keys
        .iter()
        .map(|k| json!({"type": "public-key", "id": k.cred_id}))
        .collect();
    Json(json!({
        "rp": {"id": rp.id, "name": "Mail"},
        "user": {"id": handle, "name": "owner", "displayName": "Owner"},
        "challenge": chal,
        "pubKeyCredParams": [
            {"type": "public-key", "alg": passkey::ALG_ES256},
            {"type": "public-key", "alg": passkey::ALG_RS256},
        ],
        "authenticatorSelection": {
            "residentKey": "required",
            "requireResidentKey": true,
            "userVerification": "required",
        },
        "attestation": "none",
        "excludeCredentials": exclude,
        "timeout": TIMEOUT_MS,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct AttestationResponse {
    #[serde(rename = "clientDataJSON")]
    client_data_json: String,
    #[serde(rename = "attestationObject")]
    attestation_object: String,
}

#[derive(Deserialize)]
pub struct RegisterFinish {
    response: AttestationResponse,
    /// Label the user typed; defaults to "Passkey".
    #[serde(default)]
    name: Option<String>,
}

fn label(name: Option<String>) -> String {
    let n: String = name.unwrap_or_default().trim().chars().take(64).collect();
    if n.is_empty() { "Passkey".into() } else { n }
}

/// `POST /auth/passkey/register/finish`: verify and store; `{"ok":true,"name":…}`.
async fn register_finish(
    State(state): State<AppState>,
    Extension(cur): Extension<Current>,
    Json(f): Json<RegisterFinish>,
) -> Response {
    let rp = match may_register(&state, &cur) {
        Ok(rp) => rp,
        Err(why) => return json_err(StatusCode::FORBIDDEN, why),
    };
    let refused = || json_err(StatusCode::BAD_REQUEST, "Passkey not accepted");
    let (Some(cd), Some(att)) = (
        b64url_decode(&f.response.client_data_json),
        b64url_decode(&f.response.attestation_object),
    ) else {
        return refused();
    };
    let Some((chal, opened)) = open_challenge(&cd, "reg", &cur.id_hash) else {
        return refused();
    };
    let cred = match passkey::verify_registration(&rp, &chal, &cd, &att) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "passkey registration refused");
            return refused();
        }
    };
    if !consume(&state, opened).await {
        return refused();
    }
    let name = label(f.name);
    let n = name.clone();
    let stored = state
        .db
        .call(move |c| {
            db_auth::insert_passkey(
                c,
                &cred.cred_id,
                &cred.public_key,
                cred.alg,
                i64::from(cred.sign_count),
                &n,
                db::now_unix(),
            )
        })
        .await;
    match stored {
        Ok(()) => {
            tracing::info!("passkey added");
            Json(json!({"ok": true, "name": name})).into_response()
        }
        // Constraint: the credential is registered already.
        Err(_) => json_err(StatusCode::BAD_REQUEST, "Passkey already registered"),
    }
}

/// `POST /auth/passkey/login/start` (anonymous): request options for a discoverable passkey.
async fn login_start(State(state): State<AppState>) -> Response {
    let Some(rp) = rp(&state) else {
        return json_err(StatusCode::SERVICE_UNAVAILABLE, "bad base_url");
    };
    Json(assert_options(&rp, &new_challenge("login", ""))).into_response()
}

/// `POST /auth/stepup/start`: same options, purpose `stepup`, bound to this session.
async fn stepup_start(
    State(state): State<AppState>,
    Extension(cur): Extension<Current>,
) -> Response {
    let Some(rp) = rp(&state) else {
        return json_err(StatusCode::SERVICE_UNAVAILABLE, "bad base_url");
    };
    Json(assert_options(&rp, &new_challenge("stepup", &cur.id_hash))).into_response()
}

#[derive(Deserialize)]
pub struct AssertionResponse {
    #[serde(rename = "clientDataJSON")]
    client_data_json: String,
    #[serde(rename = "authenticatorData")]
    authenticator_data: String,
    signature: String,
    #[serde(rename = "userHandle", default)]
    user_handle: Option<String>,
}

#[derive(Deserialize)]
pub struct AssertFinish {
    #[serde(rename = "rawId")]
    raw_id: String,
    response: AssertionResponse,
}

/// Verify an assertion against the stored passkey and the `purpose` challenge (bound to
/// `binding`); on success the challenge is used up and the counter and `last_used` are
/// stored. Errors are logged, never shown.
async fn check_assertion(state: &AppState, f: AssertFinish, purpose: &str, binding: &str) -> bool {
    let Some(rp) = rp(state) else {
        return false;
    };
    let decoded = (
        b64url_decode(&f.raw_id),
        b64url_decode(&f.response.client_data_json),
        b64url_decode(&f.response.authenticator_data),
        b64url_decode(&f.response.signature),
    );
    let (Some(raw_id), Some(cd), Some(ad), Some(sig)) = decoded else {
        return false;
    };
    let uh = match f.response.user_handle.as_deref() {
        None | Some("") => None,
        Some(h) => match b64url_decode(h) {
            Some(v) => Some(v),
            None => return false,
        },
    };
    let Some((chal, opened)) = open_challenge(&cd, purpose, binding) else {
        return false;
    };
    let cred_id = b64url_encode(&raw_id);
    let id = cred_id.clone();
    let found = state
        .db
        .call(move |c| {
            let handle = db_auth::kv_get(c, "user_handle")?.unwrap_or_default();
            Ok((db_auth::get_passkey(c, &id)?, handle))
        })
        .await;
    let Ok((Some(pk), handle)) = found else {
        return false;
    };
    let handle = b64url_decode(&handle).unwrap_or_default();
    let stored = Stored {
        public_key: &pk.public_key,
        sign_count: u32::try_from(pk.sign_count).unwrap_or(u32::MAX),
    };
    let a = Assertion {
        client_data_json: &cd,
        authenticator_data: &ad,
        signature: &sig,
        user_handle: uh.as_deref(),
    };
    let count = match passkey::verify_assertion(&rp, &chal, &handle, stored, a) {
        Ok(n) => n,
        Err(passkey::Error::SignCount) => {
            tracing::warn!(cred_id = %cred_id, "passkey sign count regression (cloned key?)");
            return false;
        }
        Err(e) => {
            tracing::warn!(error = %e, "passkey assertion refused");
            return false;
        }
    };
    if !consume(state, opened).await {
        return false;
    }
    state
        .db
        .call(move |c| db_auth::update_passkey_use(c, &cred_id, i64::from(count), db::now_unix()))
        .await
        .unwrap_or(false)
}

fn pre_name(base_url: &str) -> &'static str {
    if session::is_loopback_http(base_url) {
        PRE_PLAIN
    } else {
        PRE_HOST
    }
}

fn pre_cookie(base_url: &str, value: &str, max_age: i64) -> String {
    let secure = if session::is_loopback_http(base_url) {
        ""
    } else {
        "Secure; "
    };
    format!(
        "{}={value}; {secure}HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}",
        pre_name(base_url)
    )
}

fn with_cookie(mut res: Response, cookie: &str) -> Response {
    if let Ok(v) = HeaderValue::from_str(cookie) {
        res.headers_mut().append(header::SET_COOKIE, v);
    }
    res
}

/// `POST /auth/passkey/login/finish` (anonymous). Password set: pre-auth ticket cookie +
/// `{"next":"password"}`; else a full session + `{"next":"/"}`. Failure: 401
/// `{"error":"Login failed"}`.
async fn login_finish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(f): Json<AssertFinish>,
) -> Response {
    if !check_assertion(&state, f, "login", "").await {
        return json_err(StatusCode::UNAUTHORIZED, LOGIN_FAILED);
    }
    let base = state.cfg.server.base_url.clone();
    let has_pw = state
        .db
        .call(|c| Ok(db_auth::kv_get(c, "password_hash")?.is_some()))
        .await;
    match has_pw {
        Ok(true) => {
            let raw = session::new_id();
            let key = format!("pre:{}", session::hash_id(&raw));
            let put = state
                .db
                .call(move |c| {
                    db_auth::kv_set_expiring(c, &key, "1", db::now_unix() + CEREMONY_SECS)
                })
                .await;
            if let Err(e) = put {
                return internal("pre ticket", e);
            }
            let res = Json(json!({"next": "password"})).into_response();
            with_cookie(res, &pre_cookie(&base, &raw, CEREMONY_SECS))
        }
        Ok(false) => {
            let old = session::from_headers(&headers, &base).map(str::to_owned);
            let b = base.clone();
            let set = state
                .db
                .call(move |c| {
                    session::rotate(
                        c,
                        &b,
                        old.as_deref(),
                        "full",
                        "passkey",
                        db::now_unix(),
                        true,
                    )
                })
                .await;
            match set {
                Ok(cookie) => {
                    tracing::info!("passkey login");
                    with_cookie(Json(json!({"next": "/"})).into_response(), &cookie)
                }
                Err(e) => internal("session", e),
            }
        }
        Err(e) => internal("password lookup", e),
    }
}

/// `POST /auth/stepup/finish`: renew this session's step-up window (10 min).
async fn stepup_finish(
    State(state): State<AppState>,
    Extension(cur): Extension<Current>,
    Json(f): Json<AssertFinish>,
) -> Response {
    if !check_assertion(&state, f, "stepup", &cur.id_hash).await {
        return json_err(StatusCode::UNAUTHORIZED, "Step-up failed");
    }
    let until = db::now_unix() + session::STEPUP_SECS;
    match state
        .db
        .call(move |c| db_auth::set_stepup(c, &cur.id_hash, until))
        .await
    {
        Ok(_) => Json(json!({"ok": true, "stepup_until": until})).into_response(),
        Err(e) => internal("step-up", e),
    }
}

#[derive(Deserialize)]
pub struct PasswordLogin {
    password: String,
}

/// `POST /auth/password/login` (form `password`), the second stage after a passkey.
/// No valid pre-auth ticket: 401, counters untouched. Locked: 429. Wrong: 401 + count.
/// Failures render the login page with the generic "Login failed".
/// Right: full session, 303 to `/`. The ticket is single use and cleared in every answer.
async fn password_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(f): Form<PasswordLogin>,
) -> Response {
    let base = state.cfg.server.base_url.clone();
    let clear = pre_cookie(&base, "", 0);
    let fail = async |status: StatusCode| with_cookie(login_failed(&state, status).await, &clear);
    let Some(ticket) = session::read_cookie(&headers, pre_name(&base))
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
    else {
        return fail(StatusCode::UNAUTHORIZED).await;
    };
    let key = format!("pre:{}", session::hash_id(&ticket));
    let taken = state
        .db
        .call(move |c| {
            let now = db::now_unix();
            let ok = db_auth::kv_take(c, &key, now)?.is_some();
            let (_, until) = db_auth::pw_fail_get(c)?;
            Ok((ok, until > now, db_auth::kv_get(c, "password_hash")?))
        })
        .await;
    let (phc, locked) = match taken {
        Ok((true, locked, Some(phc))) => (phc, locked),
        Ok(_) => return fail(StatusCode::UNAUTHORIZED).await,
        Err(e) => return internal("pre ticket", e),
    };
    if locked {
        return fail(StatusCode::TOO_MANY_REQUESTS).await;
    }
    if !password::verify(f.password, phc).await {
        tracing::warn!("password login failed");
        if let Err(e) = state
            .db
            .call(|c| db_auth::pw_fail_record(c, db::now_unix()))
            .await
        {
            tracing::warn!(error = %e, "pw_fail record failed");
        }
        return fail(StatusCode::UNAUTHORIZED).await;
    }
    let old = session::from_headers(&headers, &base).map(str::to_owned);
    let b = base.clone();
    let set = state
        .db
        .call(move |c| {
            db_auth::pw_fail_reset(c)?;
            session::rotate(
                c,
                &b,
                old.as_deref(),
                "full",
                "passkey+password",
                db::now_unix(),
                true,
            )
        })
        .await;
    match set {
        Ok(cookie) => {
            tracing::info!("passkey + password login");
            let res = with_cookie(Redirect::to("/").into_response(), &cookie);
            with_cookie(res, &clear)
        }
        Err(e) => internal("session", e),
    }
}

// ---------------------------------------------------------- break-glass (A9, D12)

/// How long `/auth/enrol` takes the secret after process start.
pub const ENROL_WINDOW: Duration = Duration::from_secs(15 * 60);

static ENROL_START: OnceLock<Instant> = OnceLock::new();

/// Start the enrol window; the first call wins (`web::router_with_limits` calls it at
/// start-up). Tests call it first with a past instant to see the window closed.
pub fn start_enrol_window(at: Instant) {
    let _ = ENROL_START.set(at);
}

/// Open while less than [`ENROL_WINDOW`] has passed since `start` (closed if `now` is
/// before `start`).
pub fn enrol_window_open(start: Instant, now: Instant) -> bool {
    now.checked_duration_since(start)
        .is_some_and(|d| d < ENROL_WINDOW)
}

fn enrol_open() -> bool {
    ENROL_START
        .get()
        .is_some_and(|s| enrol_window_open(*s, Instant::now()))
}

/// The configured enrol secret, if set and not blank. Never logged.
fn enrol_secret(state: &AppState) -> Option<String> {
    crate::config::resolve_secret(&state.cfg.server.enrol_secret_env)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The session the request carries, if live (`/auth/enrol` is public, so the middleware
/// does not look it up).
async fn current(state: &AppState, headers: &HeaderMap) -> Option<Current> {
    let raw = session::from_headers(headers, &state.cfg.server.base_url)?.to_owned();
    state
        .db
        .call(move |c| session::lookup(c, &raw, db::now_unix()))
        .await
        .ok()
        .flatten()
}

fn enrol_form(state: &AppState, status: StatusCode, error: Option<&str>) -> Response {
    let open = enrol_open() && enrol_secret(state).is_some();
    let env = &state.cfg.server.enrol_secret_env;
    (status, auth_templates::enrol_form(open, env, error)).into_response()
}

/// `GET /auth/enrol`: an enrol session gets the add-passkey / set-password page; anyone
/// else the secret form while the window is open, else the "closed" text.
async fn enrol_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(flash): Query<Flash>,
) -> Response {
    if let Some(cur) = current(&state, &headers).await
        && cur.scope == "enrol"
    {
        let r = state
            .db
            .call(|c| {
                Ok((
                    db_auth::passkey_count(c)?,
                    db_auth::kv_get(c, "password_hash")?.is_some(),
                ))
            })
            .await;
        return match r {
            Ok((passkeys, has_pw)) => auth_templates::enrol_session(&EnrolSession {
                passkeys,
                has_pw,
                flash: message(&flash),
            })
            .into_response(),
            Err(e) => {
                tracing::warn!(error = %e, "enrol page failed");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        };
    }
    enrol_form(&state, StatusCode::OK, None)
}

#[derive(Deserialize)]
pub struct EnrolForm {
    #[serde(default)]
    secret: String,
}

/// `POST /auth/enrol` (form `secret`). Window closed: 403. Own global 1 / s gate
/// (`enrol_attempt_at`, 429), separate from token login. Wrong, unset or already used secret: 401 "Enrol failed". Right:
/// mark it used (`enrol_used:<sha256>`), delete ALL sessions, start a 15 min `enrol`
/// session, 303 to `/auth/enrol`.
async fn enrol_submit(State(state): State<AppState>, Form(f): Form<EnrolForm>) -> Response {
    if !enrol_open() {
        return enrol_form(&state, StatusCode::FORBIDDEN, None);
    }
    let now = now_ms();
    match state
        .db
        .call(move |c| db_auth::attempt_gate(c, db_auth::ENROL_GATE, now))
        .await
    {
        Ok(true) => {}
        Ok(false) => return enrol_form(&state, StatusCode::TOO_MANY_REQUESTS, Some(ENROL_FAILED)),
        Err(e) => return internal("enrol gate", e),
    }
    let refused = |why: &str| {
        tracing::warn!("enrol refused: {why}");
        enrol_form(&state, StatusCode::UNAUTHORIZED, Some(ENROL_FAILED))
    };
    let Some(expected) = enrol_secret(&state) else {
        return refused("no secret set");
    };
    if !token_matches(&expected, f.secret.trim()) {
        return refused("wrong secret");
    }
    let used_key = format!("enrol_used:{}", session::hash_id(&expected));
    let base = state.cfg.server.base_url.clone();
    let r = state
        .db
        .call(move |c| {
            let now = db::now_unix();
            let tx = c.transaction()?;
            if db_auth::kv_get(&tx, &used_key)?.is_some() {
                return Ok(None);
            }
            db_auth::kv_set(&tx, &used_key, &now.to_string())?;
            let n = db_auth::delete_all_sessions(&tx)?;
            let cookie = session::rotate(&tx, &base, None, "enrol", "enrol", now, true)?;
            tx.commit()?;
            Ok(Some((cookie, n)))
        })
        .await;
    match r {
        Ok(Some((cookie, n))) => {
            tracing::info!(revoked = n, "enrol used");
            with_cookie(Redirect::to("/auth/enrol").into_response(), &cookie)
        }
        Ok(None) => refused("secret already used"),
        Err(e) => internal("enrol", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enrol_window_is_15_minutes() {
        let start = Instant::now();
        assert!(enrol_window_open(start, start));
        assert!(enrol_window_open(
            start,
            start + Duration::from_secs(14 * 60 + 59)
        ));
        assert!(!enrol_window_open(
            start,
            start + Duration::from_secs(15 * 60)
        ));
        assert!(!enrol_window_open(start, start + Duration::from_secs(3600)));
        assert!(!enrol_window_open(start + Duration::from_secs(1), start));
    }
}
