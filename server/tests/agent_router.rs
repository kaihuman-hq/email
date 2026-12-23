//! WP-A security tests 1, 8 and the metadata: route split (bearer never reaches the web app,
//! a cookie never reaches /mcp), access-token states, disabled = not mounted.

mod common;
use axum::body::Body;
use axum::http::{StatusCode, header};
use common::agent::*;
use email_server::db::{self, agent_auth as store};

async fn web(app: &axum::Router, method: &str, uri: &str, bearer: Option<&str>) -> Res {
    let mut b = rq(method, uri)
        .header("sec-fetch-site", "same-origin")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(t) = bearer {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    send(
        app,
        b.body(Body::from("to=a%40b.c&subject=x&body=y")).unwrap(),
    )
    .await
}

#[tokio::test]
async fn bearer_on_web_routes_is_no_credential() {
    let st = state();
    let app = app(&st);
    let (_, access, _) = connect(&app, &st).await;
    for (m, u) in [
        ("GET", "/"),
        ("POST", "/send"),
        ("GET", "/drafts/new"),
        ("PUT", "/drafts/new"),
        ("GET", "/security"),
        ("GET", "/security/agents"),
        ("GET", "/oauth/resume"),
        ("GET", "/sidebar"),
    ] {
        let none = web(&app, m, u, None).await;
        let with = web(&app, m, u, Some(&access)).await;
        assert_eq!(
            (none.status, none.location()),
            (with.status, with.location()),
            "{m} {u}"
        );
        assert!(
            none.status != StatusCode::OK || u == "/",
            "{m} {u} open without a session"
        );
    }
}

#[tokio::test]
async fn cookie_on_mcp_is_401() {
    let st = state();
    let app = app(&st);
    let cookie = common::fresh_session_cookie(&st);
    let r = send(
        &app,
        rq("POST", "/mcp")
            .header(header::COOKIE, &cookie)
            .header("sec-fetch-site", "same-origin")
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let www = r.headers[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert!(
        www.contains(
            "resource_metadata=\"https://mail.example/.well-known/oauth-protected-resource/mcp\""
        ),
        "{www}"
    );
    // The session cookie is not a bearer token either.
    let raw = cookie.split_once('=').unwrap().1;
    assert_eq!(mcp(&app, raw).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn one_401_text_for_unknown_expired_revoked() {
    let st = state();
    let app = app(&st);
    let (_, access, refresh) = connect(&app, &st).await;
    let unknown = mcp(&app, "kma_0000").await;
    let as_refresh = mcp(&app, &refresh).await;
    st.db
        .with_conn(|c| {
            c.execute(
                "UPDATE agent_tokens SET expires_at = ?1 WHERE kind = 'a'",
                [db::now_unix() - 1],
            )?;
            Ok(())
        })
        .unwrap();
    let expired = mcp(&app, &access).await;
    for r in [&unknown, &as_refresh, &expired] {
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
        assert_eq!(r.body, unknown.body);
    }
    assert!(r_scope(&unknown));
    // Scheme is case-insensitive.
    let r = send(
        &app,
        rq("POST", "/mcp")
            .header(header::AUTHORIZATION, format!("bearer {access}"))
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::UNAUTHORIZED,
        "expired token, but parsed"
    );
    // Malformed headers.
    for h in [
        "Basic abc",
        "Bearer",
        "bearer x",
        &format!("Bearer {}", "a".repeat(300)),
    ] {
        let r = send(
            &app,
            rq("POST", "/mcp")
                .header(header::AUTHORIZATION, h)
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{h}");
    }
}

#[tokio::test]
async fn suspended_paused_and_wrong_net() {
    let st = state();
    let app = app(&st);
    let (_, access, _) = connect(&app, &st).await;
    let gid = mcp(&app, &access).await.json()["grant"]
        .as_str()
        .unwrap()
        .to_string();
    st.db
        .with_conn(|c| store::suspend_grant(c, &gid, db::now_unix()))
        .unwrap();
    assert_eq!(mcp(&app, &access).await.status, StatusCode::FORBIDDEN);
    st.db.with_conn(|c| store::resume_grant(c, &gid)).unwrap();
    st.db
        .with_conn(|c| email_server::agent::pause::set_paused(c, true))
        .unwrap();
    assert_eq!(
        mcp(&app, &access).await.status,
        StatusCode::SERVICE_UNAVAILABLE
    );
    st.db
        .with_conn(|c| email_server::agent::pause::set_paused(c, false))
        .unwrap();
    assert_eq!(mcp(&app, &access).await.status, StatusCode::OK);
    // Net class anthropic: IP outside, IP absent, list empty.
    st.db
        .with_conn(|c| {
            c.execute("UPDATE agent_grants SET net = 'anthropic'", [])?;
            Ok(())
        })
        .unwrap();
    assert_eq!(mcp(&app, &access).await.status, StatusCode::OK);
    // Outside, absent, and absent with a plain `x-client-ip` claiming an Anthropic address
    // (never read: only the signed header carries the IP).
    for (ip, plain) in [("8.8.8.8", None), ("", None), ("", Some(ANTHROPIC_IP))] {
        let mut b =
            rq_ip("POST", "/mcp", ip).header(header::AUTHORIZATION, format!("Bearer {access}"));
        if let Some(p) = plain {
            b = b.header("x-client-ip", p);
        }
        let r = send(&app, b.body(Body::from("{}")).unwrap()).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{ip:?} {plain:?}");
    }
    let audited: i64 = st
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT count(*) FROM agent_audit WHERE event = 'net_refused'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(audited, 3);
}

#[tokio::test]
async fn empty_cidr_list_refuses_anthropic_grants() {
    let st = state_with(true, &[]);
    let app = app(&st);
    st.db
        .with_conn(|c| {
            let (gid, tok) = email_server::agent::tokens::create_personal(
                c,
                "cli",
                &[email_server::agent::contract::Scope::MailRead],
                "anthropic",
                1,
                db::now_unix(),
            )?
            .unwrap();
            c.execute("INSERT INTO app_kv(key, value) VALUES ('t', ?1)", [tok])?;
            let _ = gid;
            Ok(())
        })
        .unwrap();
    let tok: String = st
        .db
        .with_conn(|c| Ok(c.query_row("SELECT value FROM app_kv WHERE key='t'", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(mcp(&app, &tok).await.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn first_use_is_audited_and_notified_once() {
    let st = state();
    let app = app(&st);
    let (_, access, _) = connect(&app, &st).await;
    mcp(&app, &access).await;
    mcp(&app, &access).await;
    let (a, n): (i64, i64) = st
        .db
        .with_conn(|c| {
            Ok((
                c.query_row(
                    "SELECT count(*) FROM agent_audit WHERE event = 'first_use'",
                    [],
                    |r| r.get(0),
                )?,
                c.query_row(
                    "SELECT count(*) FROM push_notes WHERE title = 'Agent access used'",
                    [],
                    |r| r.get(0),
                )?,
            ))
        })
        .unwrap();
    assert_eq!((a, n), (1, 1));
}

/// Personal tokens: only the listed addresses; a call from an address the token has not used
/// before is audited and notifies the owner (the first use notifies once, as before); a
/// connector grant from new Anthropic addresses does not.
#[tokio::test]
async fn personal_token_allow_list_and_new_address_alert() {
    let st = state();
    let app = app(&st);
    let tok = st
        .db
        .with_conn(|c| {
            Ok(email_server::agent::tokens::create_personal(
                c,
                "cli",
                &[email_server::agent::contract::Scope::MailRead],
                "cidr:203.0.113.0/24",
                7,
                db::now_unix(),
            )?
            .unwrap()
            .1)
        })
        .unwrap();
    let call = |ip: &'static str| {
        rq_ip("POST", "/mcp", ip)
            .header(header::AUTHORIZATION, format!("Bearer {tok}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap()
    };
    let count = |sql: &str| -> i64 {
        st.db
            .with_conn(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
            .unwrap()
    };
    assert_eq!(
        send(&app, call("198.51.100.7")).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(send(&app, call("")).await.status, StatusCode::FORBIDDEN);
    assert_eq!(send(&app, call("203.0.113.7")).await.status, StatusCode::OK);
    assert_eq!(send(&app, call("203.0.113.7")).await.status, StatusCode::OK);
    assert_eq!(
        count("SELECT count(*) FROM push_notes WHERE title = 'Agent access used'"),
        1
    );
    assert_eq!(
        count("SELECT count(*) FROM agent_audit WHERE event = 'new_ip'"),
        0
    );
    assert_eq!(send(&app, call("203.0.113.8")).await.status, StatusCode::OK);
    assert_eq!(send(&app, call("203.0.113.8")).await.status, StatusCode::OK);
    assert_eq!(send(&app, call("203.0.113.7")).await.status, StatusCode::OK);
    assert_eq!(
        count("SELECT count(*) FROM agent_audit WHERE event = 'new_ip'"),
        1
    );
    let note: String = st
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT body FROM push_notes WHERE title = 'Agent token used from a new address'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert!(note.contains("203.0.113.8"), "{note}");
    assert_eq!(count("SELECT count(*) FROM agent_grant_ips"), 2);
    // A connector grant (Anthropic addresses change) records the address but sends no alert.
    let (_, access, _) = connect(&app, &st).await;
    for ip in [ANTHROPIC_IP, "160.79.104.11"] {
        let r = send(
            &app,
            rq_ip("POST", "/mcp", ip)
                .header(header::AUTHORIZATION, format!("Bearer {access}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "{ip}");
    }
    assert_eq!(
        count("SELECT count(*) FROM agent_audit WHERE event = 'new_ip'"),
        1
    );
}

#[tokio::test]
async fn metadata_documents() {
    let st = state();
    let app = app(&st);
    for p in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/mcp",
    ] {
        let j = send(&app, rq("GET", p).body(Body::empty()).unwrap())
            .await
            .json();
        assert_eq!(j["resource"], RES);
        assert_eq!(j["authorization_servers"], serde_json::json!([BASE]));
        assert_eq!(j["bearer_methods_supported"], serde_json::json!(["header"]));
        assert!(
            j["scopes_supported"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s != "offline_access")
        );
    }
    let j = send(
        &app,
        rq("GET", "/.well-known/oauth-authorization-server")
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .json();
    assert_eq!(j["issuer"], BASE);
    assert_eq!(
        j["authorization_endpoint"],
        format!("{BASE}/oauth/authorize")
    );
    assert_eq!(j["token_endpoint"], format!("{BASE}/oauth/token"));
    assert_eq!(
        j["code_challenge_methods_supported"],
        serde_json::json!(["S256"])
    );
    assert_eq!(
        j["token_endpoint_auth_methods_supported"],
        serde_json::json!(["client_secret_post"])
    );
    assert_eq!(
        j["grant_types_supported"],
        serde_json::json!(["authorization_code", "refresh_token"])
    );
    assert_eq!(j["response_types_supported"], serde_json::json!(["code"]));
    assert_eq!(j["authorization_response_iss_parameter_supported"], true);
    assert!(
        j["scopes_supported"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s == "offline_access")
    );
    assert!(j.get("registration_endpoint").is_none());
    assert!(j.get("client_id_metadata_document_supported").is_none());
}

#[tokio::test]
async fn disabled_means_not_mounted() {
    let st = state_with(false, &[]);
    let app = app(&st);
    for (m, p) in [
        ("POST", "/mcp"),
        ("POST", "/oauth/token"),
        ("GET", "/.well-known/oauth-authorization-server"),
        ("GET", "/.well-known/oauth-protected-resource/mcp"),
    ] {
        let r = send(&app, rq(m, p).body(Body::empty()).unwrap()).await;
        // Not mounted: the web stack answers (no session = login redirect / 401), never the agent code.
        assert!(
            r.status == StatusCode::NOT_FOUND
                || r.location() == Some("/login")
                || r.status == StatusCode::FORBIDDEN,
            "{p}: {}",
            r.status
        );
        assert!(
            !r.body.contains("issuer") && !r.headers.contains_key(header::WWW_AUTHENTICATE),
            "{p}"
        );
    }
    let c = common::fresh_session_cookie(&st);
    for p in ["/oauth/authorize", "/oauth/resume"] {
        let r = send(
            &app,
            rq("GET", p)
                .header(header::COOKIE, &c)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        // Unknown paths get the app (shell or 404), never OAuth code.
        assert!(
            !r.body.contains("data-oauth-error") && !r.body.contains("Connect an agent"),
            "{p}"
        );
        assert!(
            set_cookie(&r.headers, "__Host-agent_req").is_none() && r.location().is_none(),
            "{p}"
        );
    }
}

fn r_scope(r: &Res) -> bool {
    r.headers[header::WWW_AUTHENTICATE]
        .to_str()
        .unwrap()
        .contains("scope=\"mail.search mail.read\"")
}

#[tokio::test]
async fn lowercase_bearer_scheme_works() {
    let st = state();
    let app = app(&st);
    let (_, access, _) = connect(&app, &st).await;
    let r = send(
        &app,
        rq("POST", "/mcp")
            .header(header::AUTHORIZATION, format!("bearer {access}"))
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
}
