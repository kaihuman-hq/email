//! Auth routes (round 3, WS-A): password setting (A5) and passkey ceremonies (A6).
//! Anonymous entry points are listed in `auth::is_public`; enrol sessions reach only the
//! ones in `auth::enrol_allowed`.

use axum::extract::{Extension, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Json, Router};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::limit::RequestBodyLimitLayer;

use super::AppState;
use super::auth::login_failed;
use super::auth_templates::LOGIN_FAILED;
use super::session::{self, Current};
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

/// Store a fresh challenge for `purpose` and return it.
async fn new_challenge(state: &AppState, purpose: &'static str) -> db::DbResult<String> {
    let chal = random_b64(32);
    let c = chal.clone();
    state
        .db
        .call(move |conn| db_auth::put_challenge(conn, &c, purpose, db::now_unix(), CEREMONY_SECS))
        .await?;
    Ok(chal)
}

/// Take the challenge a clientDataJSON claims; `Some` only when it existed, was live and was
/// issued for `purpose` (single use either way).
async fn take_challenge(state: &AppState, client_data: &[u8], purpose: &str) -> Option<String> {
    let chal = passkey::client_challenge(client_data).ok()?;
    if chal.is_empty() || chal.len() > 128 {
        return None;
    }
    let key = format!("chal:{chal}");
    let got = state
        .db
        .call(move |c| db_auth::kv_take(c, &key, db::now_unix()))
        .await
        .ok()
        .flatten()?;
    (got == purpose).then_some(chal)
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
    let chal = match new_challenge(&state, "reg").await {
        Ok(c) => c,
        Err(e) => return internal("challenge", e),
    };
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
    let Some(chal) = take_challenge(&state, &cd, "reg").await else {
        return refused();
    };
    let cred = match passkey::verify_registration(&rp, &chal, &cd, &att) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "passkey registration refused");
            return refused();
        }
    };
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
    match new_challenge(&state, "login").await {
        Ok(chal) => Json(assert_options(&rp, &chal)).into_response(),
        Err(e) => internal("challenge", e),
    }
}

/// `POST /auth/stepup/start`: same options, purpose `stepup`.
async fn stepup_start(State(state): State<AppState>) -> Response {
    let Some(rp) = rp(&state) else {
        return json_err(StatusCode::SERVICE_UNAVAILABLE, "bad base_url");
    };
    match new_challenge(&state, "stepup").await {
        Ok(chal) => Json(assert_options(&rp, &chal)).into_response(),
        Err(e) => internal("challenge", e),
    }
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

/// Verify an assertion against the stored passkey and the `purpose` challenge; on success
/// the counter and `last_used` are stored. Errors are logged, never shown.
async fn check_assertion(state: &AppState, f: AssertFinish, purpose: &str) -> bool {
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
    let Some(chal) = take_challenge(state, &cd, purpose).await else {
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
    if !check_assertion(&state, f, "login").await {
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
                    session::rotate(c, &b, old.as_deref(), "full", "passkey", db::now_unix())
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
    if !check_assertion(&state, f, "stepup").await {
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
