//! WP-A security tests 4-7 over HTTP: authorize, consent, token endpoint, refresh; full flow.

mod common;
use axum::body::Body;
use axum::http::{StatusCode, header};
use common::agent::*;
use email_server::agent::clients;
use email_server::agent::oauth::pct_encode;
use email_server::db::{self, agent_auth as store, auth};
use email_server::web::session;

async fn authorize(app: &axum::Router, uri: &str, cookie: Option<&str>) -> Res {
    let mut b = rq("GET", uri)
        .header("sec-fetch-site", "cross-site")
        .header("sec-fetch-mode", "navigate")
        .header("sec-fetch-dest", "document");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    send(app, b.body(Body::empty()).unwrap()).await
}

fn is_error_page(r: &Res) -> bool {
    r.location().is_none() && r.body.contains("data-oauth-error") && r.status.is_client_error()
}

#[tokio::test]
async fn authorize_needs_an_open_window_used_once() {
    let st = state();
    let app = app(&st);
    let (c, _) = client(&st, "any");
    st.db
        .with_conn(|x| store::set_connect_until(x, &c.id, 0))
        .unwrap();
    let r = authorize(&app, &authorize_url(&c.id, ""), None).await;
    assert!(is_error_page(&r), "{} {:?}", r.status, r.location());

    st.db
        .with_conn(|x| store::set_connect_until(x, &c.id, db::now_unix() + 600))
        .unwrap();
    let first = authorize(&app, &authorize_url(&c.id, ""), None).await;
    assert_eq!(first.status, StatusCode::SEE_OTHER);
    assert_eq!(
        first.location(),
        Some("/login"),
        "signed out: sign in first"
    );
    assert!(set_cookie(&first.headers, "__Host-agent_req").is_some());
    let second = authorize(&app, &authorize_url(&c.id, ""), None).await;
    assert!(is_error_page(&second), "window is single use");
}

#[tokio::test]
async fn bad_client_or_redirect_gets_an_error_page_without_location() {
    let st = state();
    let app = app(&st);
    let (c, _) = client(&st, "any");
    let base = authorize_url(&c.id, "");
    let swap = |from: &str, to: &str| base.replace(&pct_encode(from), &pct_encode(to));
    let cases = [
        base.replace(&c.id, "kmc_0000000000000000"),
        swap(
            clients::CLAUDE_AI,
            "https://claude.ai/api/mcp/auth_callback/",
        ),
        swap(
            clients::CLAUDE_AI,
            "https://claude.ai/api/mcp/auth_callbackx",
        ),
        swap(
            clients::CLAUDE_AI,
            "https://Claude.ai/api/mcp/auth_callback",
        ),
        swap(
            clients::CLAUDE_AI,
            "https://claude.ai:443/api/mcp/auth_callback",
        ),
        swap(
            clients::CLAUDE_AI,
            "https://x@claude.ai/api/mcp/auth_callback",
        ),
        swap(
            clients::CLAUDE_AI,
            "https://claude.ai/api/mcp/auth_callback#f",
        ),
        swap(clients::CLAUDE_AI, "https://claude.ai/api/mcp"),
        format!("{base}&client_id={}", c.id),
    ];
    for (i, u) in cases.iter().enumerate() {
        let r = authorize(&app, u, None).await;
        assert!(
            is_error_page(&r),
            "case {i}: {} {:?}",
            r.status,
            r.location()
        );
    }
    // The window survives: none of these used it.
    let ok = authorize(&app, &base, None).await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn protocol_errors_redirect_with_iss_and_keep_the_window() {
    let st = state();
    let app = app(&st);
    let (c, _) = client(&st, "any");
    let base = authorize_url(&c.id, "");
    let cases = [
        (
            base.replace("code_challenge_method=S256", "code_challenge_method=plain"),
            "invalid_request",
        ),
        (
            base.replace("&code_challenge_method=S256", ""),
            "invalid_request",
        ),
        (base.replace("&code_challenge=", "&x="), "invalid_request"),
        (
            base.replace("response_type=code", "response_type=token"),
            "unsupported_response_type",
        ),
        (
            base.replace(&pct_encode(RES), &pct_encode("https://mail.example/other")),
            "invalid_target",
        ),
        (
            base.replace(&format!("&resource={}", pct_encode(RES)), ""),
            "invalid_target",
        ),
        (
            base.replace("mail.search%20mail.read", "mail.search%20admin"),
            "invalid_scope",
        ),
    ];
    for (u, want) in cases {
        let r = authorize(&app, &u, None).await;
        let loc = r.location().unwrap_or_else(|| panic!("{want}: {}", r.body));
        assert!(loc.starts_with(clients::CLAUDE_AI), "{loc}");
        assert_eq!(param(loc, "error").as_deref(), Some(want), "{loc}");
        assert_eq!(param(loc, "iss").as_deref(), Some(BASE));
        assert!(param(loc, "code").is_none());
    }
    let ok = authorize(&app, &base, None).await;
    assert_eq!(ok.location(), Some("/login"));
}

#[tokio::test]
async fn signed_out_owner_resumes_after_login_through_the_index() {
    let st = state();
    let app = app(&st);
    passkey(&st);
    let (c, _) = client(&st, "any");
    let r = authorize(&app, &authorize_url(&c.id, ""), None).await;
    let rc = set_cookie(&r.headers, "__Host-agent_req").unwrap();
    let sess = common::fresh_session_cookie(&st);
    let idx = send(
        &app,
        rq("GET", "/")
            .header(header::COOKIE, format!("{sess}; {rc}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(idx.location(), Some("/oauth/resume"));
    let page = send(
        &app,
        rq("GET", "/oauth/resume")
            .header(header::COOKIE, format!("{sess}; {rc}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(
        page.body
            .contains("Continue only if you started this in Claude yourself, now.")
    );
    assert!(page.body.contains("claude.ai"), "redirect host shown");
    // The consent form's answer is a 302 to the redirect URI; browsers check `form-action`
    // on that redirect, so the page allows exactly the registered redirect origin.
    let csp = page
        .headers
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        csp.contains("form-action 'self' https://claude.ai;"),
        "consent CSP: {csp}"
    );
    assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
    // Deny comes first (default button).
    assert!(page.body.find("value=\"deny\"").unwrap() < page.body.find("value=\"allow\"").unwrap());
    // Another session cannot pick the request up.
    let other = common::fresh_session_cookie(&st);
    let page2 = send(
        &app,
        rq("GET", "/oauth/resume")
            .header(header::COOKIE, format!("{other}; {rc}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(is_error_page(&page2), "{}", page2.status);
    // Without a pending request the index is the app.
    let plain = send(
        &app,
        rq("GET", "/")
            .header(header::COOKIE, &sess)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(plain.status, StatusCode::OK);
}

fn no_code(r: &Res) -> bool {
    r.location().is_none_or(|l| param(l, "code").is_none())
}

const ALLOW: &str = "req={req}&decision=allow&scope=mail.search&life=7";

#[tokio::test]
async fn consent_refusals() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    // No session.
    let r = consent(&app, &f, "", ALLOW).await;
    assert!(
        no_code(&r) && r.location() == Some("/login"),
        "{:?}",
        r.location()
    );
    // Enrol session.
    let enrol = st
        .db
        .with_conn(|c| session::create(c, "enrol", "enrol", db::now_unix()))
        .unwrap();
    let r = consent(&app, &f, &format!("__Host-mail_session={enrol}"), ALLOW).await;
    assert!(no_code(&r), "enrol");
    // Cross-site POST.
    let r = send(
        &app,
        rq("POST", "/oauth/consent")
            .header(header::COOKIE, &f.session)
            .header("sec-fetch-site", "cross-site")
            .header("sec-fetch-mode", "navigate")
            .header("sec-fetch-dest", "document")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(ALLOW.replace("{req}", &f.req)))
            .unwrap(),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    // Request id of another session.
    let other = common::fresh_session_cookie(&st);
    let r = consent(&app, &f, &other, ALLOW).await;
    assert!(
        no_code(&r) && r.status == StatusCode::FORBIDDEN,
        "other session"
    );
    // Scope not in the request / unknown.
    for bad in ["organize.write", "admin"] {
        let r = consent(
            &app,
            &f,
            &f.session,
            &format!("req={{req}}&decision=allow&scope=mail.search&scope={bad}"),
        )
        .await;
        assert!(no_code(&r) && r.status == StatusCode::FORBIDDEN, "{bad}");
    }
    // Nothing ticked.
    let r = consent(&app, &f, &f.session, "req={req}&decision=allow").await;
    assert!(no_code(&r), "empty");
    // Stale step-up (121 s).
    let h = session::hash_id(f.session.split_once('=').unwrap().1);
    let now = db::now_unix();
    st.db
        .with_conn(|c| auth::set_stepup(c, &h, now + 600 - 121))
        .unwrap();
    let r = consent(&app, &f, &f.session, ALLOW).await;
    assert!(
        no_code(&r) && r.status == StatusCode::FORBIDDEN,
        "stale step-up"
    );
    // Fresh again: allowed once; replay refused.
    st.db
        .with_conn(|c| auth::set_stepup(c, &h, now + 600))
        .unwrap();
    let ok = consent(&app, &f, &f.session, ALLOW).await;
    assert!(param(ok.location().unwrap(), "code").is_some());
    let again = consent(&app, &f, &f.session, ALLOW).await;
    assert!(
        no_code(&again) && again.status == StatusCode::FORBIDDEN,
        "replay"
    );
}

#[tokio::test]
async fn consent_needs_a_passkey() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    st.db
        .with_conn(|c| {
            c.execute("DELETE FROM passkeys", [])?;
            Ok(())
        })
        .unwrap();
    let r = consent(&app, &f, &f.session, ALLOW).await;
    assert!(no_code(&r) && r.status == StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn deny_redirects_access_denied_with_iss() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    let r = consent(&app, &f, &f.session, "req={req}&decision=deny").await;
    let loc = r.location().unwrap();
    assert!(loc.starts_with(clients::CLAUDE_AI));
    assert_eq!(param(loc, "error").as_deref(), Some("access_denied"));
    assert_eq!(param(loc, "iss").as_deref(), Some(BASE));
    assert_eq!(param(loc, "state").as_deref(), Some("st8"));
    assert!(param(loc, "code").is_none());
}

#[tokio::test]
async fn token_endpoint_refusals() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    let r = consent(&app, &f, &f.session, ALLOW).await;
    let code = param(r.location().unwrap(), "code").unwrap();
    let good = code_body(&f, &code);
    let (other, other_secret) = client(&st, "any");
    let cases: Vec<(String, &str)> = vec![
        (good.replace(&f.secret, "kms_wrong"), "invalid_client"),
        (good.replace(&f.secret, &other_secret), "invalid_client"),
        (good.replace(&f.client.id, "kmc_nope"), "invalid_client"),
        (
            good.replace("grant_type=authorization_code", "grant_type=password"),
            "unsupported_grant_type",
        ),
        (format!("{good}&code=x"), "invalid_request"),
        (
            good.replace(&pct_encode(RES), &pct_encode("https://other.example/mcp")),
            "invalid_target",
        ),
    ];
    for (body, want) in cases {
        let t = token(&app, &st, &body).await;
        assert_eq!(t.json()["error"], want, "{body}");
        assert_eq!(t.headers[header::CACHE_CONTROL], "no-store");
    }
    // JSON body refused.
    open_gate(&st);
    let j = send(
        &app,
        rq("POST", "/oauth/token")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"grant_type":"authorization_code"}"#))
            .unwrap(),
    )
    .await;
    assert_eq!(j.status, StatusCode::BAD_REQUEST);
    assert_eq!(j.headers[header::CACHE_CONTROL], "no-store");
    // Code of another client (other's secret, other's id).
    let theirs = good
        .replace(&f.client.id, &other.id)
        .replace(&f.secret, &other_secret);
    let t = token(&app, &st, &theirs).await;
    assert_eq!(t.json()["error"], "invalid_grant");
    // Wrong verifier / wrong redirect over HTTP.
    let wv = good.replace(
        VERIFIER,
        "x-wrong-verifier-0123456789-0123456789-0123456789",
    );
    assert_eq!(token(&app, &st, &wv).await.json()["error"], "invalid_grant");
}

#[tokio::test]
async fn another_clients_attempt_does_not_burn_the_code() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    let r = consent(&app, &f, &f.session, ALLOW).await;
    let code = param(r.location().unwrap(), "code").unwrap();
    let good = code_body(&f, &code);
    let (other, other_secret) = client(&st, "any");
    let theirs = good
        .replace(&f.client.id, &other.id)
        .replace(&f.secret, &other_secret);
    assert_eq!(
        token(&app, &st, &theirs).await.json()["error"],
        "invalid_grant"
    );
    assert_eq!(token(&app, &st, &good).await.status, StatusCode::OK);
}

#[tokio::test]
async fn garbage_secrets_cannot_hold_the_gate_shut() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    let r = consent(&app, &f, &f.session, ALLOW).await;
    let code = param(r.location().unwrap(), "code").unwrap();
    open_gate(&st);
    for _ in 0..5 {
        let bad = send(
            &app,
            rq("POST", "/oauth/token")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    code_body(&f, &code).replace(&f.secret, "kms_bad"),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
    }
    // No open_gate: the failed attempts used no slot.
    let ok = send(
        &app,
        rq("POST", "/oauth/token")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(code_body(&f, &code)))
            .unwrap(),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
}

#[tokio::test]
async fn pause_and_revoke_all_close_windows_and_stop_token_issue() {
    use email_server::agent::pause;
    let st = state();
    let app = app(&st);
    let (f, _, rt) = connect(&app, &st).await;
    st.db
        .with_conn(|c| store::set_connect_until(c, &f.client.id, db::now_unix() + 600))
        .unwrap();
    st.db.with_conn(|c| pause::set_paused(c, true)).unwrap();
    let t = token(&app, &st, &refresh_body(&f, &rt)).await;
    assert_eq!(t.status, StatusCode::SERVICE_UNAVAILABLE);
    let a = authorize(&app, &authorize_url(&f.client.id, ""), None).await;
    assert!(is_error_page(&a));
    st.db.with_conn(|c| pause::set_paused(c, false)).unwrap();
    let a = authorize(&app, &authorize_url(&f.client.id, ""), None).await;
    assert!(is_error_page(&a), "pause closed the window");
    st.db
        .with_conn(|c| store::set_connect_until(c, &f.client.id, db::now_unix() + 600))
        .unwrap();
    st.db
        .with_conn(|c| store::revoke_all(c, db::now_unix()))
        .unwrap();
    let a = authorize(&app, &authorize_url(&f.client.id, ""), None).await;
    assert!(is_error_page(&a), "revoke all closed the window");
}

#[tokio::test]
async fn head_does_not_use_the_window() {
    let st = state();
    let app = app(&st);
    let (c, _) = client(&st, "any");
    let h = send(
        &app,
        rq("HEAD", &authorize_url(&c.id, ""))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(h.location().is_none());
    let g = authorize(&app, &authorize_url(&c.id, ""), None).await;
    assert_eq!(g.location(), Some("/login"));
}

#[tokio::test]
async fn resume_error_clears_the_request_cookie() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    st.db
        .with_conn(|c| {
            c.execute("DELETE FROM oauth_requests", [])?;
            Ok(())
        })
        .unwrap();
    let r = send(
        &app,
        rq("GET", "/oauth/resume")
            .header(header::COOKIE, format!("{}; {}", f.session, f.req_cookie))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(is_error_page(&r));
    let cleared = r.headers.get_all(header::SET_COOKIE).iter().any(|v| {
        let v = v.to_str().unwrap();
        v.starts_with("__Host-agent_req=;") && v.contains("Max-Age=0")
    });
    assert!(cleared);
}

#[tokio::test]
async fn no_code_secret_or_request_id_in_db_or_debug_logs() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    let r = consent(&app, &f, &f.session, ALLOW).await;
    let code = param(r.location().unwrap(), "code").unwrap();
    let t = token(&app, &st, &code_body(&f, &code)).await;
    let j = t.json();
    let dump = common::agent::dump_db(&st);
    assert!(dump.contains(&f.client.id));
    for v in [
        code.as_str(),
        f.req.as_str(),
        f.secret.as_str(),
        j["access_token"].as_str().unwrap(),
        j["refresh_token"].as_str().unwrap(),
    ] {
        assert!(!dump.contains(v), "stored raw");
    }
}

#[tokio::test]
async fn code_used_twice_revokes_and_rate_gate_429() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    let r = consent(&app, &f, &f.session, ALLOW).await;
    let code = param(r.location().unwrap(), "code").unwrap();
    let t = token(&app, &st, &code_body(&f, &code)).await;
    assert_eq!(t.status, StatusCode::OK, "{}", t.body);
    assert_eq!(t.headers[header::CACHE_CONTROL], "no-store");
    let at = t.json()["access_token"].as_str().unwrap().to_string();
    assert_eq!(t.json()["token_type"], "Bearer");
    assert_eq!(t.json()["scope"], "mail.search");
    // Gate: a second request inside the same second.
    let fast = send(
        &app,
        rq("POST", "/oauth/token")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(code_body(&f, &code)))
            .unwrap(),
    )
    .await;
    assert_eq!(fast.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(fast.headers[header::CACHE_CONTROL], "no-store");
    let again = token(&app, &st, &code_body(&f, &code)).await;
    assert_eq!(again.json()["error"], "invalid_grant");
    assert_eq!(
        mcp(&app, &at).await.status,
        StatusCode::UNAUTHORIZED,
        "grant revoked"
    );
}

#[tokio::test]
async fn expired_code_is_refused() {
    let st = state();
    let app = app(&st);
    let f = to_consent(&app, &st).await;
    let r = consent(&app, &f, &f.session, ALLOW).await;
    let code = param(r.location().unwrap(), "code").unwrap();
    st.db
        .with_conn(|c| {
            c.execute(
                "UPDATE oauth_codes SET expires_at = ?1",
                [db::now_unix() - 1],
            )?;
            Ok(())
        })
        .unwrap();
    assert_eq!(
        token(&app, &st, &code_body(&f, &code)).await.json()["error"],
        "invalid_grant"
    );
}

#[tokio::test]
async fn full_flow_refresh_three_times_then_revoke() {
    let st = state();
    let app = app(&st);
    let (f, access, mut rt) = connect(&app, &st).await;
    let m = mcp(&app, &access).await;
    assert_eq!(m.status, StatusCode::OK, "{}", m.body);
    assert_eq!(
        m.json()["scopes"],
        serde_json::json!(["mail.search", "mail.read"])
    );
    assert_eq!(m.json()["ip"], ANTHROPIC_IP);
    let mut last = access;
    for _ in 0..3 {
        let t = token(&app, &st, &refresh_body(&f, &rt)).await;
        assert_eq!(t.status, StatusCode::OK, "{}", t.body);
        rt = t.json()["refresh_token"].as_str().unwrap().to_string();
        last = t.json()["access_token"].as_str().unwrap().to_string();
        assert_eq!(mcp(&app, &last).await.status, StatusCode::OK);
    }
    // Scope can only shrink.
    let wide = token(
        &app,
        &st,
        &format!("{}&scope=organize.write", refresh_body(&f, &rt)),
    )
    .await;
    assert_eq!(wide.json()["error"], "invalid_scope");
    // Revoke the grant: calls answer 401.
    let gid = m.json()["grant"].as_str().unwrap().to_string();
    st.db
        .with_conn(|c| store::revoke_grant(c, &gid, db::now_unix()))
        .unwrap();
    assert_eq!(mcp(&app, &last).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        token(&app, &st, &refresh_body(&f, &rt)).await.json()["error"],
        "invalid_grant"
    );
}

#[tokio::test]
async fn refresh_reuse_after_30_s_revokes_audits_and_notifies() {
    let st = state();
    let app = app(&st);
    let (f, _, rt) = connect(&app, &st).await;
    let t = token(&app, &st, &refresh_body(&f, &rt)).await;
    let s1 = t.json()["access_token"].as_str().unwrap().to_string();
    st.db
        .with_conn(|c| {
            c.execute(
                "UPDATE agent_tokens SET used_at = used_at - 31 WHERE used_at IS NOT NULL",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let late = token(&app, &st, &refresh_body(&f, &rt)).await;
    assert_eq!(late.json()["error"], "invalid_grant");
    assert_eq!(mcp(&app, &s1).await.status, StatusCode::UNAUTHORIZED);
    let (audit, notes): (i64, i64) = st
        .db
        .with_conn(|c| {
            Ok((
                c.query_row(
                    "SELECT count(*) FROM agent_audit WHERE event = 'token_reuse'",
                    [],
                    |r| r.get(0),
                )?,
                c.query_row(
                    "SELECT count(*) FROM push_notes WHERE title = 'Agent access revoked'",
                    [],
                    |r| r.get(0),
                )?,
            ))
        })
        .unwrap();
    assert_eq!((audit, notes), (1, 1));
}

#[tokio::test]
async fn lost_answer_within_30_s_gets_s2() {
    let st = state();
    let app = app(&st);
    let (f, _, rt) = connect(&app, &st).await;
    let a = token(&app, &st, &refresh_body(&f, &rt)).await;
    let b = token(&app, &st, &refresh_body(&f, &rt)).await;
    assert_eq!((a.status, b.status), (StatusCode::OK, StatusCode::OK));
    let c = token(&app, &st, &refresh_body(&f, &rt)).await;
    assert_eq!(c.json()["error"], "invalid_grant");
}

/// A refresh obeys the grant's network class and suspension like a bearer call: a stolen
/// refresh token cannot rotate from elsewhere (which would also trip reuse detection for the
/// owner), and a suspended grant gets no new tokens. Neither refusal burns the token.
#[tokio::test]
async fn refresh_checks_network_class_and_suspension() {
    let st = state();
    let app = app(&st);
    let (f, _, rt) = connect(&app, &st).await;
    let set = |sql: &str| {
        st.db.with_conn(|c| Ok(c.execute(sql, [])?)).unwrap();
    };
    set("UPDATE oauth_clients SET net = 'anthropic'");
    set("UPDATE agent_grants SET net = 'anthropic'");
    let t = token(&app, &st, &refresh_body(&f, &rt)).await;
    assert!(t.status.is_client_error(), "no Anthropic IP: {}", t.body);
    set("UPDATE oauth_clients SET net = 'any'");
    set("UPDATE agent_grants SET net = 'any', suspended_at = 1");
    let t = token(&app, &st, &refresh_body(&f, &rt)).await;
    assert_eq!(t.json()["error"], "invalid_grant", "suspended: {}", t.body);
    set("UPDATE agent_grants SET suspended_at = NULL");
    let t = token(&app, &st, &refresh_body(&f, &rt)).await;
    assert_eq!(t.status, StatusCode::OK, "token kept: {}", t.body);
}
