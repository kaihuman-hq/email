//! Calendar JSON API against an in-process mock of Google: cache, stale refresh, write-through,
//! If-Match, notify default, read-only / not-connected states, error hygiene.

mod common;
use axum::http::StatusCode;
use common::gcal::{self, DEC, Reply, ev, events_uri, send};
use email_server::web::sse::UiEvent;
use serde_json::{Value, json};

async fn seeded() -> (
    axum::Router,
    email_server::web::AppState,
    std::sync::Arc<gcal::Mock>,
    String,
) {
    let (base, m) = gcal::mock().await;
    m.events.lock().unwrap().extend([
        ev(
            "a1",
            "Standup",
            "2026-12-15T10:00:00+01:00",
            "2026-12-15T10:30:00+01:00",
        ),
        ev(
            "b2",
            "Review",
            "2026-12-16T14:00:00+01:00",
            "2026-12-16T15:00:00+01:00",
        ),
    ]);
    let (app, st) = gcal::app(&base);
    gcal::connect(&st);
    let cookie = common::cookie_for("https://mail.test");
    (app, st, m, cookie)
}

fn ids(r: &Reply) -> Vec<String> {
    r.json["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn list_fills_cache_and_second_call_skips_upstream() {
    let (app, _st, m, ck) = seeded().await;
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r), ["a1", "b2"]);
    assert_eq!(r.json["connected"], true);
    assert_eq!(r.json["writable"], true);
    assert_eq!(r.json["stale"], false);
    assert_eq!(r.json["tz"], "Europe/Berlin");
    assert_eq!(m.lists(), 1);
    let q = m.last("GET").query;
    for p in [
        "singleEvents=true",
        "maxResults=2500",
        "showDeleted=false",
        "timeMin=2026-11-30T00%3A00%3A00Z",
        "timeMax=2027-01-02T00%3A00%3A00Z",
    ] {
        assert!(q.contains(p), "{p} in {q}");
    }
    assert_eq!(m.last("GET").auth, format!("Bearer {}", gcal::TOKEN));
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    assert_eq!(ids(&r), ["a1", "b2"]);
    assert_eq!(m.lists(), 1, "served from the cache");
    // `fresh=1` waits for a new fetch.
    let r = send(&app, "GET", &format!("{}&fresh=1", events_uri()), &ck, None).await;
    assert_eq!(r.json["stale"], false);
    assert_eq!(m.lists(), 2);
}

#[tokio::test]
async fn stale_month_is_served_at_once_then_refreshed() {
    let (app, st, m, ck) = seeded().await;
    send(&app, "GET", &events_uri(), &ck, None).await;
    st.db
        .with_conn(|c| {
            c.execute("UPDATE cal_windows SET fetched_at = fetched_at - 120", [])?;
            Ok(())
        })
        .unwrap();
    m.events.lock().unwrap().push(ev(
        "c3",
        "New",
        "2026-12-17T09:00:00+01:00",
        "2026-12-17T10:00:00+01:00",
    ));
    let mut rx = st.ui_tx.subscribe();
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    assert_eq!(r.json["stale"], true);
    assert_eq!(ids(&r), ["a1", "b2"], "old data first");
    for _ in 0..100 {
        if m.lists() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(m.lists(), 2);
    assert_eq!(rx.recv().await.unwrap(), UiEvent::CalChanged);
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    assert_eq!(r.json["stale"], false);
    assert_eq!(ids(&r), ["a1", "b2", "c3"]);
    assert_eq!(m.lists(), 2);
}

#[tokio::test]
async fn range_and_ids_are_validated() {
    let (app, _st, m, ck) = seeded().await;
    let r = send(
        &app,
        "GET",
        &format!("/calendar/events?from=0&to={}", 101 * 86_400),
        &ck,
        None,
    )
    .await;
    assert_eq!(
        (r.status, r.json["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid"))
    );
    let r = send(&app, "GET", "/calendar/events?from=5&to=5", &ck, None).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = send(&app, "GET", "/calendar/events/a.b", &ck, None).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = send(
        &app,
        "POST",
        "/calendar/events",
        &ck,
        Some(json!({"summary": "x"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert!(
        m.seen().iter().all(|s| s.path == "/token"),
        "nothing reached the calendar"
    );
}

#[tokio::test]
async fn create_update_delete_write_through_and_upsert() {
    let (app, st, m, ck) = seeded().await;
    send(&app, "GET", &events_uri(), &ck, None).await;
    let mut rx = st.ui_tx.subscribe();
    // Create: notify absent -> sendUpdates=none, conferenceDataVersion=1.
    let body = json!({"summary": "Lunch", "start": {"local": "2026-12-18T12:00", "tz": "Europe/Berlin"},
        "end": {"local": "2026-12-18T13:00", "tz": "Europe/Berlin"}, "attendees": ["guest@example.com"]});
    let r = send(&app, "POST", "/calendar/events", &ck, Some(body.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["id"], "new1");
    assert_eq!(r.json["summary"], "Lunch");
    let q = m.last("POST").query;
    assert!(
        q.contains("sendUpdates=none") && q.contains("conferenceDataVersion=1"),
        "{q}"
    );
    assert_eq!(rx.recv().await.unwrap(), UiEvent::CalChanged);
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    assert!(ids(&r).contains(&"new1".to_string()));
    assert_eq!(m.lists(), 1, "upserted, no refetch");
    // notify:true -> all.
    let mut b2 = body.clone();
    b2["notify"] = json!(true);
    send(&app, "POST", "/calendar/events", &ck, Some(b2)).await;
    assert!(m.last("POST").query.contains("sendUpdates=all"));
    // Update with the etag -> If-Match, cache shows the change.
    let r = send(
        &app,
        "POST",
        "/calendar/events/a1",
        &ck,
        Some(json!({"summary": "Standup 2", "etag": "\"e-a1\""})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["summary"], "Standup 2");
    assert_eq!(m.last("PATCH").if_match.as_deref(), Some("\"e-a1\""));
    assert!(m.last("PATCH").query.contains("sendUpdates=none"));
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    let a1 = r.json["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "a1")
        .unwrap()
        .clone();
    assert_eq!(a1["summary"], "Standup 2");
    // Delete.
    let etag = a1["etag"].as_str().unwrap().to_string();
    let r = send(
        &app,
        "POST",
        "/calendar/events/a1/delete",
        &ck,
        Some(json!({"etag": etag})),
    )
    .await;
    assert_eq!(
        (r.status, r.json["ok"].clone()),
        (StatusCode::OK, json!(true))
    );
    assert_eq!(m.last("DELETE").if_match.as_deref(), Some(etag.as_str()));
    assert!(m.last("DELETE").query.contains("sendUpdates=none"));
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    assert!(!ids(&r).contains(&"a1".to_string()));
    assert_eq!(m.lists(), 1);
}

#[tokio::test]
async fn if_match_412_is_changed_and_the_month_is_refetched() {
    let (app, _st, m, ck) = seeded().await;
    send(&app, "GET", &events_uri(), &ck, None).await;
    let r = send(
        &app,
        "POST",
        "/calendar/events/a1",
        &ck,
        Some(json!({"summary": "X", "etag": "\"old\""})),
    )
    .await;
    assert_eq!(
        (r.status, r.json["error"].as_str()),
        (StatusCode::CONFLICT, Some("changed"))
    );
    let r = send(
        &app,
        "POST",
        "/calendar/events/a1/delete",
        &ck,
        Some(json!({"etag": "\"old\""})),
    )
    .await;
    assert_eq!(
        (r.status, r.json["error"].as_str()),
        (StatusCode::CONFLICT, Some("changed"))
    );
    assert_eq!(
        m.events.lock().unwrap().len(),
        2,
        "nothing changed upstream"
    );
    send(&app, "GET", &events_uri(), &ck, None).await;
    assert_eq!(m.lists(), 2, "window invalidated");
}

#[tokio::test]
async fn rsvp_patches_the_own_attendee() {
    let (app, _st, m, ck) = seeded().await;
    {
        let mut e = m.events.lock().unwrap();
        e[1]["attendees"] = json!([{"email": "boss@example.com", "organizer": true, "responseStatus": "accepted"},
            {"email": "me@gmail.com", "self": true, "responseStatus": "needsAction"}]);
    }
    send(&app, "GET", &events_uri(), &ck, None).await;
    let r = send(
        &app,
        "POST",
        "/calendar/events/b2/rsvp",
        &ck,
        Some(json!({"answer": "declined"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["my_status"], "declined");
    let sent: Value = serde_json::from_str(&m.last("PATCH").body).unwrap();
    assert_eq!(sent["attendees"][1]["responseStatus"], "declined");
    let r = send(
        &app,
        "POST",
        "/calendar/events/b2/rsvp",
        &ck,
        Some(json!({"answer": "maybe"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn one_event_carries_the_masters_rrule() {
    let (app, _st, m, ck) = seeded().await;
    {
        let mut e = m.events.lock().unwrap();
        e.push(ev(
            "ser",
            "Weekly",
            "2026-12-01T09:00:00+01:00",
            "2026-12-01T10:00:00+01:00",
        ));
        e[2]["recurrence"] = json!(["RRULE:FREQ=WEEKLY;BYDAY=TU"]);
        let mut inst = ev(
            "ser_20261208",
            "Weekly",
            "2026-12-08T09:00:00+01:00",
            "2026-12-08T10:00:00+01:00",
        );
        inst["recurringEventId"] = json!("ser");
        e.push(inst);
    }
    send(&app, "GET", &events_uri(), &ck, None).await;
    let r = send(&app, "GET", "/calendar/events/ser_20261208", &ck, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["recurring_id"], "ser");
    assert_eq!(r.json["rrule"], json!(["RRULE:FREQ=WEEKLY;BYDAY=TU"]));
    let list = send(&app, "GET", &events_uri(), &ck, None).await;
    let inst = list.json["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "ser_20261208")
        .unwrap()
        .clone();
    assert_eq!(inst["rrule"], json!([]), "lists carry no rrule");
}

#[tokio::test]
async fn legacy_token_is_read_only() {
    let (base, m) = gcal::mock().await;
    m.events.lock().unwrap().push(ev(
        "a1",
        "Standup",
        "2026-12-15T10:00:00+01:00",
        "2026-12-15T10:30:00+01:00",
    ));
    // `PATH` also stands in for the legacy refresh token.
    let (app, _st) = gcal::app_with(&base, "PATH");
    let ck = common::cookie_for("https://mail.test");
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    assert_eq!(
        (r.json["connected"].clone(), r.json["writable"].clone()),
        (json!(false), json!(false))
    );
    assert_eq!(ids(&r), ["a1"]);
    let body =
        json!({"summary": "x", "start": {"date": "2026-12-20"}, "end": {"date": "2026-12-21"}});
    for (uri, b) in [
        ("/calendar/events", body.clone()),
        ("/calendar/events/a1", body.clone()),
        ("/calendar/events/a1/delete", json!({})),
        ("/calendar/events/a1/rsvp", json!({"answer": "accepted"})),
    ] {
        let r = send(&app, "POST", uri, &ck, Some(b)).await;
        assert_eq!(
            (r.status, r.json["error"].as_str()),
            (StatusCode::CONFLICT, Some("read_only")),
            "{uri}"
        );
    }
    assert!(
        m.seen()
            .iter()
            .all(|s| s.method == "POST" && s.path == "/token" || s.method == "GET")
    );
    let page = send(&app, "GET", "/calendar", &ck, None).await;
    assert!(page.text.contains("Connect Google Calendar to edit"));
    assert!(page.text.contains(r#"data-writable="false""#));
}

#[tokio::test]
async fn not_connected_answers_empty_and_never_calls_google() {
    let (base, m) = gcal::mock().await;
    let (app, _st) = gcal::app(&base);
    let ck = common::cookie_for("https://mail.test");
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["connected"], false);
    assert_eq!(r.json["writable"], false);
    assert_eq!(r.json["events"], json!([]));
    let r = send(
        &app,
        "POST",
        "/calendar/events",
        &ck,
        Some(
            json!({"summary": "x", "start": {"date": "2026-12-20"}, "end": {"date": "2026-12-21"}}),
        ),
    )
    .await;
    assert_eq!(
        (r.status, r.json["error"].as_str()),
        (StatusCode::CONFLICT, Some("not_connected"))
    );
    assert!(m.seen().is_empty());
}

#[tokio::test]
async fn upstream_failure_is_a_502_without_url_token_or_upstream_text() {
    let (app, _st, m, ck) = seeded().await;
    m.fail_list.store(true, std::sync::atomic::Ordering::SeqCst);
    let r = send(&app, "GET", &events_uri(), &ck, None).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    assert_eq!(r.json["error"], "google");
    for bad in [
        "127.0.0.1",
        "tok-secret",
        "SECRET-UPSTREAM",
        "refresh-SECRET",
        "http://",
    ] {
        assert!(!r.text.contains(bad), "{bad} in {}", r.text);
    }
}

#[tokio::test]
async fn shell_has_the_contract_attributes() {
    let (app, _st, _m, ck) = seeded().await;
    let r = send(&app, "GET", "/calendar?v=month&d=2026-12-15", &ck, None).await;
    assert_eq!(r.status, StatusCode::OK);
    for p in [
        r#"id="calendar""#,
        r#"data-view="month""#,
        r#"data-date="2026-12-15""#,
        r#"data-writable="true""#,
        r#"data-connected="true""#,
    ] {
        assert!(r.text.contains(p), "{p}");
    }
    // The toolbar is built by the browser (view.ts); the shell must not render a second one.
    for p in [
        "data-cal-quick",
        "data-cal-sync",
        "data-cal=\"new\"",
        "cal-toolbar",
    ] {
        assert!(!r.text.contains(p), "{p} must not be in the shell");
    }
    let r = send(&app, "GET", "/calendar?v=evil%22&d=x", &ck, None).await;
    assert!(r.text.contains(r#"data-view="week""#) && !r.text.contains("evil"));
    let _ = DEC;
}
