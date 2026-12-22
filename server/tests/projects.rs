//! Projects over HTTP (docs/workflow-api.md, "Projects"): pages, JSON, create / rename /
//! delete, assign (one, bulk), the `/send` project field, and the `/view/project` rows.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, projects, workflow as wf};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
[providers.cf]
type = "cloudflare"
account_id = "a"
api_token_env = "X"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "cf"
default = true
"#;

struct Ctx {
    app: Router,
    state: AppState,
    _rx: mpsc::Receiver<email_server::imap::ImapCommand>,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(1024);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    Ctx {
        app: router(state.clone()),
        state,
        _rx: rx,
    }
}

/// A thread of one message; `from` / `labels` set, container as given.
fn add(s: &AppState, n: i64, c: Container, from: &str, labels: &[&str]) {
    s.db.with_conn(|conn| {
        let m = NewMessage {
            gm_msgid: n,
            gm_thrid: n,
            imap_uid: n as u32,
            message_id_header: format!("<m{n}@x>"),
            from_addr: from.into(),
            to_addrs: vec!["me@a.com".into()],
            subject: format!("subject {n}"),
            body_text: "hello".into(),
            labels: labels.iter().map(|l| l.to_string()).collect(),
            received_at: 1_700_000_000 + n,
            ..Default::default()
        };
        upsert_message(conn, &m, c)?;
        Ok(())
    })
    .unwrap();
}

async fn raw(
    app: &Router,
    method: &str,
    uri: &str,
    body: &str,
    json: bool,
) -> (StatusCode, String) {
    let mut r = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if json {
        r = r.header(header::ACCEPT, "application/json");
    }
    let res = app
        .clone()
        .oneshot(r.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

async fn j(app: &Router, method: &str, uri: &str, body: &str) -> (StatusCode, serde_json::Value) {
    let (st, b) = raw(app, method, uri, body, true).await;
    (
        st,
        serde_json::from_str(&b).unwrap_or(serde_json::Value::Null),
    )
}

async fn html(app: &Router, uri: &str) -> (StatusCode, String) {
    raw(app, "GET", uri, "", false).await
}

fn count(s: &AppState, sql: &str) -> i64 {
    let sql = sql.to_string();
    s.db.with_conn(move |c| Ok(c.query_row(&sql, [], |r| r.get(0))?))
        .unwrap()
}

fn queue_cmds(s: &AppState) -> Vec<String> {
    s.db.with_conn(|c| {
        let mut st = c.prepare("SELECT cmd FROM imap_queue ORDER BY id")?;
        Ok(st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
    })
    .unwrap()
}

fn job_keys(s: &AppState) -> Vec<String> {
    s.db.with_conn(|c| {
        let mut st = c.prepare("SELECT key FROM imap_jobs ORDER BY rowid")?;
        Ok(st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
    })
    .unwrap()
}

async fn create(c: &Ctx, name: &str) {
    let (st, v) = j(&c.app, "POST", "/projects", &format!("name={name}")).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
}

#[tokio::test]
async fn create_returns_summary_and_refuses_duplicates_and_bad_names() {
    let c = ctx();
    let (st, v) = j(&c.app, "POST", "/projects", "name=Acme").await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(v["name"], "Acme");
    assert_eq!(v["label"], "Projects/Acme");
    assert_eq!(v["threads"], 0);
    assert_eq!(v["unread_threads"], 0);
    assert_eq!(v["contacts"], 0);
    assert_eq!(v["editable"], true);
    assert!(v["hue"].is_i64());
    assert!(v["last_at"].is_null());
    assert!(
        job_keys(&c.state)
            .iter()
            .any(|k| k.starts_with("label:create"))
    );
    let (st, _) = j(&c.app, "POST", "/projects", "name=acme").await;
    assert_eq!(st, StatusCode::CONFLICT);
    for bad in ["name=a%2Fb", "name=+++", "name=.."] {
        let (st, _) = j(&c.app, "POST", "/projects", bad).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{bad}");
    }
    assert_eq!(
        count(
            &c.state,
            "SELECT COUNT(*) FROM gmail_labels WHERE name LIKE 'Projects/%'"
        ),
        1
    );
}

#[tokio::test]
async fn projects_json_is_sorted_with_counts_and_hides_nothing_else() {
    let c = ctx();
    create(&c, "beta").await;
    create(&c, "Acme").await;
    add(
        &c.state,
        1,
        Container::NeedsAnswer,
        "ann@x.com",
        &["Projects/Acme"],
    );
    add(
        &c.state,
        2,
        Container::Done,
        "bob@x.com",
        &["Projects/Acme"],
    );
    let (st, v) = j(&c.app, "GET", "/projects.json", "").await;
    assert_eq!(st, StatusCode::OK);
    let a = v.as_array().unwrap();
    assert_eq!(a.len(), 2);
    assert_eq!(a[0]["name"], "Acme");
    assert_eq!(a[0]["threads"], 2);
    assert_eq!(a[0]["unread_threads"], 2);
    assert_eq!(a[0]["contacts"], 3, "ann, bob and me");
    assert_eq!(a[1]["name"], "beta");
}

#[tokio::test]
async fn page_markup_follows_the_contract_and_p_selects() {
    let c = ctx();
    create(&c, "Acme").await;
    create(&c, "Beta").await;
    add(
        &c.state,
        1,
        Container::Feed,
        "ann@x.com",
        &["Projects/Beta"],
    );
    let (st, h) = html(&c.app, "/projects").await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        h.contains(r#"id="projects""#) && h.contains(r#"data-view="projects""#),
        "{h}"
    );
    assert!(
        h.contains(r#"data-project="Acme""#),
        "first project selected: {h}"
    );
    for k in [
        "proj-side",
        "proj-side-head",
        "proj-list",
        "proj-main",
        "proj-head",
        "proj-tabs",
        "proj-mail",
        "proj-people",
        r#"data-proj-act="new""#,
        r#"data-proj-act="rename""#,
        r#"data-proj-act="delete""#,
        r#"data-proj-tab="mail""#,
        r#"data-proj-tab="people""#,
        r#"hx-get="/projects?p=Beta""#,
        r##"href="#projects?p=Beta""##,
        "data-proj-name",
        r#"hx-get="/view/project?p=Acme""#,
        r#"hx-trigger="load""#,
    ] {
        assert!(h.contains(k), "missing {k}: {h}");
    }
    let (_, h) = html(&c.app, "/projects?p=beta").await;
    assert!(h.contains(r#"data-project="Beta" data-threads="1" data-unread="1" data-editable="true" aria-selected="true""#), "{h}");
    assert!(h.contains(r#"hx-get="/view/project?p=Beta""#), "{h}");
    assert_eq!(
        html(&c.app, "/projects?p=nope").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn page_without_projects_offers_new_project() {
    let c = ctx();
    let (st, h) = html(&c.app, "/projects").await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        h.contains(r#"data-proj-act="new""#) && h.contains("class=\"empty\""),
        "{h}"
    );
}

#[tokio::test]
async fn nested_gmail_label_is_listed_read_only() {
    let c = ctx();
    add(&c.state, 1, Container::Feed, "ann@x.com", &["Projects/A/B"]);
    let (_, v) = j(&c.app, "GET", "/projects.json", "").await;
    assert_eq!(v[0]["name"], "A/B");
    assert_eq!(v[0]["editable"], false);
    let (_, h) = html(&c.app, "/projects?p=A%2FB").await;
    assert!(
        h.contains("disabled") && h.contains(r#"data-editable="false""#),
        "{h}"
    );
    let (st, _) = j(&c.app, "POST", "/projects/rename", "from=A%2FB&to=C").await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) = j(
        &c.app,
        "POST",
        "/projects/delete",
        "name=A%2FB&confirm=A%2FB",
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
}

#[tokio::test]
async fn add_and_remove_thread_queue_a_thread_wide_row_and_show_in_info() {
    let c = ctx();
    create(&c, "Acme").await;
    add(
        &c.state,
        7,
        Container::NeedsAnswer,
        "ann@x.com",
        &["\\Inbox", "Work"],
    );
    let (st, v) = j(&c.app, "GET", "/threads/7/projects", "").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["gm_thrid"], 7);
    assert_eq!(v["projects"], serde_json::json!([]));
    assert_eq!(v["available"], serde_json::json!(["Acme"]));
    let (st, v) = j(&c.app, "POST", "/threads/7/projects", "project=acme&op=add").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["projects"], serde_json::json!(["Acme"]));
    let q = queue_cmds(&c.state);
    assert_eq!(q.len(), 1, "{q:?}");
    assert!(
        q[0].contains("Projects/Acme") && q[0].contains(r#""uids":[]"#),
        "{q:?}"
    );
    // ThreadInfo: projects, and labels without them.
    let (_, v) = j(&c.app, "GET", "/labels/threads?label=Work", "").await;
    assert_eq!(v[0]["projects"], serde_json::json!(["Acme"]));
    assert_eq!(v[0]["labels"], serde_json::json!(["Work"]));
    // Adding again changes nothing.
    j(&c.app, "POST", "/threads/7/projects", "project=Acme").await;
    assert_eq!(queue_cmds(&c.state).len(), 1);
    let (_, v) = j(
        &c.app,
        "POST",
        "/threads/7/projects",
        "project=Acme&op=remove",
    )
    .await;
    assert_eq!(v["projects"], serde_json::json!([]));
    assert_eq!(queue_cmds(&c.state).len(), 2);
    // Errors.
    assert_eq!(
        j(&c.app, "POST", "/threads/7/projects", "project=Nope")
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        j(&c.app, "POST", "/threads/99/projects", "project=Acme")
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        j(&c.app, "POST", "/threads/7/projects", "project=Acme&op=zap")
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn create_flag_makes_the_project_on_the_way() {
    let c = ctx();
    add(&c.state, 7, Container::Feed, "ann@x.com", &[]);
    let (st, v) = j(
        &c.app,
        "POST",
        "/threads/7/projects",
        "project=Fresh&create=1",
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["projects"], serde_json::json!(["Fresh"]));
    assert!(job_keys(&c.state).iter().any(|k| k.contains("create")));
    let (st, _) = j(
        &c.app,
        "POST",
        "/threads/7/projects",
        "project=a%2Fb&create=1",
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn labels_and_label_picker_hide_projects() {
    let c = ctx();
    create(&c, "Acme").await;
    add(
        &c.state,
        7,
        Container::Feed,
        "ann@x.com",
        &["Work", "Projects/Acme"],
    );
    let (_, v) = j(&c.app, "GET", "/labels", "").await;
    let names: Vec<_> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, ["Work"]);
    let (_, v) = j(&c.app, "GET", "/threads/7/labels", "").await;
    assert_eq!(v["available"], serde_json::json!(["Work"]));
    let (_, h) = html(&c.app, "/sidebar").await;
    assert!(h.contains(r##"href="#projects""##), "{h}");
    assert!(!h.contains("label=Projects"), "{h}");
}

#[tokio::test]
async fn bulk_by_ids_group_and_view() {
    let c = ctx();
    create(&c, "Acme").await;
    for n in 1..=5 {
        add(&c.state, n, Container::Feed, "ann@x.com", &[]);
    }
    add(&c.state, 6, Container::NeedsAnswer, "ann@x.com", &[]);
    let (st, v) = j(
        &c.app,
        "POST",
        "/projects/bulk",
        "project=Acme&op=add&ids=1&ids=2&ids=99",
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["threads"], 2);
    assert_eq!(v["project"], "Acme");
    assert_eq!(v["changed"], serde_json::json!([1, 2]));
    // Stack.
    c.state
        .db
        .with_conn(|x| {
            for id in [3, 4] {
                wf::set_group(
                    x,
                    id,
                    Some(&email_server::workflow::Group {
                        kind: "bulk".into(),
                        key: "bulk:s".into(),
                        title: "s".into(),
                    }),
                )?;
            }
            Ok(())
        })
        .unwrap();
    let (_, v) = j(
        &c.app,
        "POST",
        "/projects/bulk",
        "project=Acme&op=add&group=bulk%3As",
    )
    .await;
    assert_eq!(v["threads"], 2);
    // Whole view.
    let (_, v) = j(
        &c.app,
        "POST",
        "/projects/bulk",
        "project=Acme&op=add&view=feed&bulk=all",
    )
    .await;
    assert_eq!(v["threads"], 1, "only thread 5 was left in feed: {v}");
    let (_, v) = j(&c.app, "GET", "/projects.json", "").await;
    assert_eq!(v[0]["threads"], 5);
    // Remove + errors.
    let (_, v) = j(
        &c.app,
        "POST",
        "/projects/bulk",
        "project=Acme&op=remove&ids=1",
    )
    .await;
    assert_eq!(v["threads"], 1);
    assert_eq!(
        j(&c.app, "POST", "/projects/bulk", "project=Nope&ids=1")
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        j(&c.app, "POST", "/projects/bulk", "project=Acme").await.0,
        StatusCode::BAD_REQUEST
    );
    let (st, v) = j(
        &c.app,
        "POST",
        "/projects/bulk",
        "project=Made&create=1&ids=6",
    )
    .await;
    assert_eq!((st, v["threads"].as_i64()), (StatusCode::OK, Some(1)));
}

#[tokio::test]
async fn rename_and_delete_over_http() {
    let c = ctx();
    create(&c, "Acme").await;
    create(&c, "Beta").await;
    add(
        &c.state,
        1,
        Container::Feed,
        "ann@x.com",
        &["Projects/Acme"],
    );
    let (st, v) = j(&c.app, "POST", "/projects/rename", "from=Acme&to=Zed").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["name"], "Zed");
    assert_eq!(v["threads"], 1);
    assert_eq!(
        j(&c.app, "POST", "/projects/rename", "from=Zed&to=beta")
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        j(&c.app, "POST", "/projects/rename", "from=Nope&to=Q")
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        j(&c.app, "POST", "/projects/rename", "from=Zed&to=a%2Fb")
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        count(
            &c.state,
            "SELECT COUNT(*) FROM thread_labels WHERE label = 'Projects/Zed'"
        ),
        1
    );
    // Delete needs the typed name.
    assert_eq!(
        j(&c.app, "POST", "/projects/delete", "name=Zed&confirm=zzz")
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        j(&c.app, "POST", "/projects/delete", "name=Zed").await.0,
        StatusCode::BAD_REQUEST
    );
    let (st, v) = j(&c.app, "POST", "/projects/delete", "name=Zed&confirm=Zed").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["deleted"], "Zed");
    assert_eq!(v["threads"], 1);
    assert_eq!(
        count(
            &c.state,
            "SELECT COUNT(*) FROM thread_labels WHERE label LIKE 'Projects/%'"
        ),
        0
    );
    assert_eq!(
        j(&c.app, "POST", "/projects/delete", "name=Zed&confirm=Zed")
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (_, v) = j(&c.app, "GET", "/projects.json", "").await;
    assert_eq!(v.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn contacts_route_lists_people_as_json_and_fragment() {
    let c = ctx();
    create(&c, "Acme").await;
    add(
        &c.state,
        1,
        Container::Feed,
        "ann@x.com",
        &["Projects/Acme"],
    );
    add(
        &c.state,
        2,
        Container::Feed,
        "bob@x.com",
        &["Projects/Acme"],
    );
    let (st, v) = j(&c.app, "GET", "/projects/contacts?p=Acme", "").await;
    assert_eq!(st, StatusCode::OK);
    let a = v.as_array().unwrap();
    let ann = a.iter().find(|x| x["addr"] == "ann@x.com").unwrap();
    assert_eq!(
        (
            ann["recv"].as_i64(),
            ann["sent"].as_i64(),
            ann["mine"].as_bool()
        ),
        (Some(1), Some(0), Some(false))
    );
    assert!(
        a.iter()
            .any(|x| x["addr"] == "me@a.com" && x["mine"] == true)
    );
    let (_, h) = html(&c.app, "/projects/contacts?p=Acme").await;
    assert!(
        h.contains(r#"class="proj-person""#)
            && h.contains(r#"data-addr="ann@x.com""#)
            && h.contains(r#"data-mine="false""#),
        "{h}"
    );
    assert_eq!(
        html(&c.app, "/projects/contacts?p=Nope").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn project_view_marks_each_kind_and_pages_by_keyset() {
    let c = ctx();
    create(&c, "Acme").await;
    let p = &["Projects/Acme"];
    add(&c.state, 1, Container::Screener, "a@x.com", p);
    add(&c.state, 2, Container::NeedsAnswer, "b@x.com", p);
    add(&c.state, 3, Container::Waiting, "c@x.com", p);
    add(&c.state, 4, Container::Feed, "d@x.com", p);
    add(&c.state, 5, Container::PaperTrail, "e@x.com", p);
    add(&c.state, 6, Container::Done, "f@x.com", p);
    add(
        &c.state,
        7,
        Container::Done,
        "g@x.com",
        &["Projects/Acme", "To do"],
    );
    add(&c.state, 8, Container::Done, "h@x.com", p);
    c.state
        .db
        .with_conn(|x| {
            x.execute(
                "UPDATE threads SET snoozed_until = 4102444800 WHERE gm_thrid = 8",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    add(
        &c.state,
        9,
        Container::Done,
        "me@a.com",
        &["Projects/Acme", "\\Sent"],
    );
    let (st, h) = html(&c.app, "/view/project?p=Acme").await;
    assert_eq!(st, StatusCode::OK);
    for (id, kind, text) in [
        (1, "screener", "Screener"),
        (2, "needs-answer", "Needs answer"),
        (3, "waiting", "Waiting"),
        (4, "feed", "Feed"),
        (5, "paper-trail", "Records"),
        (6, "done", "Done"),
        (7, "todo", "To do"),
        (8, "snoozed", "Snoozed"),
        (9, "sent", "Sent"),
    ] {
        let li = h
            .find(&format!(r#"id="t-{id}""#))
            .unwrap_or_else(|| panic!("row {id}: {h}"));
        let row = &h[li..li + h[li..].find("</li>").unwrap()];
        assert!(
            row.contains(&format!(r#"data-kind="{kind}""#)),
            "{id} {kind}: {row}"
        );
        assert!(
            row.contains(&format!(
                r#"<span class="chip chip-kind" data-kind="{kind}">{text}</span>"#
            )),
            "{id}: {row}"
        );
        assert!(
            row.contains(r#"class="chip chip-project""#) && row.contains(r#"data-project="Acme""#),
            "{id}: {row}"
        );
        assert!(id == 7 || !row.contains("chip-label"), "{id}: {row}");
    }
    assert!(!h.contains("stack-head"), "unstacked");
    // Other views show no kind chip.
    let (_, h) = html(&c.app, "/containers/feed").await;
    assert!(!h.contains("chip-kind"), "{h}");
    assert!(h.contains("chip-project"), "{h}");
    assert_eq!(
        html(&c.app, "/view/project?p=Nope").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn project_view_empty_and_keyset_tail() {
    let c = ctx();
    create(&c, "Acme").await;
    let (_, h) = html(&c.app, "/view/project?p=Acme").await;
    assert!(
        h.contains(r#"data-view="project""#) && h.contains("Shift P"),
        "{h}"
    );
    for n in 1..=230 {
        add(
            &c.state,
            n,
            Container::Feed,
            "ann@x.com",
            &["Projects/Acme"],
        );
    }
    let (_, h) = html(&c.app, "/view/project?p=Acme").await;
    assert!(
        h.contains("li class=\"more\"") || h.contains("class=\"more\""),
        "{h}"
    );
    let at = h
        .find("hx-get=\"/view/project?p=Acme&amp;after=")
        .or_else(|| h.find("hx-get=\"/view/project?p=Acme&after="))
        .expect("tail");
    let url = h[at + 8..].split('"').next().unwrap().replace("&amp;", "&");
    let (st, t) = html(&c.app, &url).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        !t.contains("list-head") && t.contains(r#"data-kind="feed""#),
        "{t}"
    );
    let first = h.matches("<li role=\"option\" id=\"t-").count();
    let second = t.matches("<li role=\"option\" id=\"t-").count();
    assert_eq!(
        (first, second),
        (100, 100),
        "pages of 100: no repeats, no gaps"
    );
    assert!(
        t.contains(r#"id="t-130""#)
            && t.contains(r#"id="t-31""#)
            && t.contains("li class=\"more\""),
        "{t}"
    );
}

// ---- compose --------------------------------------------------------------------------------

fn outbox_ids(s: &AppState) -> Vec<(String, String)> {
    s.db.with_conn(|c| {
        let mut st = c.prepare("SELECT id, payload_json FROM outbox ORDER BY rowid")?;
        let v = st
            .query_map([], |r| {
                let p: String = r.get(1)?;
                let e: email_server::sender::OutgoingEmail = serde_json::from_str(&p).unwrap();
                Ok((r.get(0)?, e.message_id))
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    })
    .unwrap()
}

#[tokio::test]
async fn send_stores_pending_per_outbox_row() {
    let c = ctx();
    create(&c, "Acme").await;
    let (st, _) = raw(
        &c.app,
        "POST",
        "/send",
        "to=a%40x.com&subject=Hi&body=Yo&project=acme",
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let rows = outbox_ids(&c.state);
    assert_eq!(rows.len(), 1);
    c.state
        .db
        .with_conn(|x| {
            assert_eq!(
                projects::pending_for_outbox(x, &rows[0].0)?.as_deref(),
                Some("Projects/Acme")
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(
        count(
            &c.state,
            "SELECT COUNT(*) FROM project_pending WHERE message_id LIKE '<%'"
        ),
        1
    );
}

#[tokio::test]
async fn separate_send_stores_one_pending_per_row() {
    let c = ctx();
    create(&c, "Acme").await;
    let (st, _) = raw(
        &c.app,
        "POST",
        "/send",
        "to=a%40x.com%2C+b%40y.com%2C+c%40z.com&subject=Hi&body=Yo&separate=1&project=Acme",
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let rows = outbox_ids(&c.state);
    assert_eq!(rows.len(), 3);
    assert_eq!(count(&c.state, "SELECT COUNT(*) FROM project_pending"), 3);
    for (id, mid) in rows {
        let n: i64 = c
            .state
            .db
            .with_conn(move |x| {
                Ok(x.query_row(
                    "SELECT COUNT(*) FROM project_pending WHERE outbox_id = ?1 AND message_id = ?2",
                    rusqlite::params![id, mid],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(n, 1);
    }
}

#[tokio::test]
async fn unknown_project_is_400_and_stores_nothing_and_create_flag_creates() {
    let c = ctx();
    let (st, _) = raw(
        &c.app,
        "POST",
        "/send",
        "to=a%40x.com&subject=Hi&body=Yo&project=Nope",
        false,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(count(&c.state, "SELECT COUNT(*) FROM outbox"), 0);
    assert_eq!(count(&c.state, "SELECT COUNT(*) FROM project_pending"), 0);
    let (st, _) = raw(
        &c.app,
        "POST",
        "/send",
        "to=a%40x.com&subject=Hi&body=Yo&project=New&create_project=1",
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(count(&c.state, "SELECT COUNT(*) FROM outbox"), 1);
    assert_eq!(
        count(
            &c.state,
            "SELECT COUNT(*) FROM project_pending WHERE label = 'Projects/New'"
        ),
        1
    );
    assert_eq!(
        count(
            &c.state,
            "SELECT COUNT(*) FROM gmail_labels WHERE name = 'Projects/New'"
        ),
        1
    );
    assert!(job_keys(&c.state).iter().any(|k| k.contains("create")));
    // A bad new name stores nothing either.
    let (st, _) = raw(
        &c.app,
        "POST",
        "/send",
        "to=a%40x.com&subject=Hi&body=Yo&project=a%2Fb&create_project=1",
        false,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(count(&c.state, "SELECT COUNT(*) FROM outbox"), 1);
}

#[tokio::test]
async fn compose_form_has_the_project_row_and_reply_preselects_its_project() {
    let c = ctx();
    create(&c, "Acme").await;
    create(&c, "Beta").await;
    add(
        &c.state,
        1,
        Container::NeedsAnswer,
        "ann@x.com",
        &["Projects/Beta"],
    );
    add(
        &c.state,
        2,
        Container::NeedsAnswer,
        "ann@x.com",
        &["Projects/Beta", "Projects/Acme"],
    );
    let (_, h) = html(&c.app, "/compose").await;
    for k in [
        r#"class="row cf-project""#,
        r#"id="compose-project""#,
        r#"name="project""#,
        r#"data-island="project-field""#,
        "data-create",
        r#"name="create_project""#,
        r#"<option value="Acme""#,
    ] {
        assert!(h.contains(k), "{k}: {h}");
    }
    assert!(
        !h.contains(r#"<option value="Acme" selected"#)
            && !h.contains(r#"<option value="Beta" selected"#),
        "{h}"
    );
    let (_, h) = html(&c.app, "/compose?thread=1").await;
    assert!(h.contains(r#"<option value="Beta" selected>"#), "{h}");
    let (_, h) = html(&c.app, "/compose?thread=2").await;
    assert!(
        !h.contains(r#"<option value="Beta" selected>"#)
            && !h.contains(r#"<option value="Acme" selected>"#),
        "two projects: none preselected"
    );
}

#[tokio::test]
async fn thread_view_has_project_button_and_chips() {
    let c = ctx();
    create(&c, "Acme").await;
    add(
        &c.state,
        1,
        Container::NeedsAnswer,
        "ann@x.com",
        &["Projects/Acme", "Work"],
    );
    let h = hx_thread(&c.app, 1).await;
    assert!(
        h.contains(r#"data-act="project""#) && h.contains("Project (Shift P)"),
        "{h}"
    );
    assert!(
        h.contains(r##"href="#projects?p=Acme""##) && h.contains("chip-project"),
        "{h}"
    );
    assert_eq!(
        h.matches("chip-label").count(),
        1,
        "only Work is a label: {h}"
    );
}

async fn hx_thread(app: &Router, id: i64) -> String {
    let r = Request::builder()
        .uri(format!("/threads/{id}"))
        .header(header::COOKIE, cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    String::from_utf8_lossy(&res.into_body().collect().await.unwrap().to_bytes()).into_owned()
}

/// One message `id` in thread `thrid` from `from` to `to` at `at` (seconds after a base).
fn msg(s: &AppState, id: i64, thrid: i64, from: &str, to: &[&str], at: i64, labels: &[&str]) {
    s.db.with_conn(|conn| {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: thrid,
            imap_uid: id as u32,
            message_id_header: format!("<t{id}@x>"),
            from_addr: from.into(),
            to_addrs: to.iter().map(|a| a.to_string()).collect(),
            subject: format!("topic {thrid}"),
            body_text: "hello".into(),
            labels: labels.iter().map(|l| l.to_string()).collect(),
            received_at: 1_700_000_000 + at,
            ..Default::default()
        };
        upsert_message(conn, &m, Container::Done)?;
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn timeline_sends_every_live_message_as_an_axis_point() {
    let c = ctx();
    create(&c, "Acme").await;
    create(&c, "Empty").await;
    create(&c, "Quiet").await;
    let p = &["Projects/Acme"];
    // Thread 10: ann writes, I answer ann + bob, ann writes twice more.
    msg(&c.state, 101, 10, "ann@x.example", &["me@a.com"], 10, p);
    msg(
        &c.state,
        102,
        10,
        "me@a.com",
        &["Ann <ann@x.example>", "bob@x.example"],
        20,
        p,
    );
    msg(&c.state, 103, 10, "ann@x.example", &["me@a.com"], 30, p);
    msg(&c.state, 104, 10, "ann@x.example", &["me@a.com"], 40, p);
    // Thread 11: my newest mail, sent from the Gmail address.
    msg(
        &c.state,
        111,
        11,
        "ME@gmail.com",
        &["Cy <cy@x.example>"],
        50,
        p,
    );
    // Thread 12: trashed, never listed.
    msg(&c.state, 121, 12, "me@a.com", &["dee@x.example"], 60, p);
    c.state
        .db
        .with_conn(|k| Ok(k.execute("UPDATE threads SET trashed_at = 1 WHERE gm_thrid = 12", [])?))
        .unwrap();
    // Quiet: received mail only.
    msg(
        &c.state,
        131,
        13,
        "ann@x.example",
        &["me@a.com"],
        70,
        &["Projects/Quiet"],
    );

    let (st, h) = html(&c.app, "/projects?p=Acme").await;
    assert_eq!(st, StatusCode::OK);
    // Above the mail list.
    assert!(
        h.find("proj-tl").unwrap() < h.find("proj-mail").unwrap(),
        "{h}"
    );
    let tl = &h[h.find("proj-tl").unwrap()..h.find("proj-mail").unwrap()];
    // Oldest first, seconds since the first mail in base 36, + sent / - received, thread index;
    // the trashed thread 12 is left out, the Gmail address counts as mine.
    for k in [
        r#"data-t0="1700000010""#,
        r#"data-thr="10 11""#,
        r#"data-pts="0-0 a+0 k-0 u-0 14+1""#,
        "></span>2 sent",
        "></span>3 received",
        r#"class="tl-axis""#,
    ] {
        assert!(tl.contains(k), "missing {k}: {tl}");
    }
    assert!(tl.contains("data-now="), "{tl}");
    // Received-only projects show their activity too; an empty one has no axis.
    let (_, h) = html(&c.app, "/projects?p=Quiet").await;
    assert!(h.contains(r#"data-pts="0-0""#), "{h}");
    let (_, h) = html(&c.app, "/projects?p=Empty").await;
    assert!(!h.contains("proj-tl"), "{h}");
}

// ---- timeline export (.md) ---------------------------------------------------------------------

#[tokio::test]
async fn timeline_export_lists_messages_in_date_order_with_thread_links() {
    let c = ctx();
    create(&c, "Acme").await;
    // Added newest first: the file must still be oldest first.
    add(
        &c.state,
        30,
        Container::Done,
        "bob@x.com",
        &["Projects/Acme"],
    );
    add(
        &c.state,
        10,
        Container::Done,
        "alice@x.com",
        &["Projects/Acme"],
    );
    add(
        &c.state,
        20,
        Container::Done,
        "me@a.com",
        &["Projects/Other"],
    );
    let (st, h, body) = export(&c.app, "/projects/export.md?p=Acme").await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(h.contains("text/markdown"), "{h}");
    assert!(
        h.contains("attachment") && h.contains("acme-timeline"),
        "{h}"
    );
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(lines[0], "# Acme");
    assert!(lines[2].starts_with("Timeline export · "), "{body}");
    let items: Vec<&&str> = lines.iter().filter(|l| l.starts_with("- ")).collect();
    assert_eq!(items.len(), 2, "{body}");
    assert!(
        items[0].contains("alice@x.com") && items[0].contains("subject 10"),
        "{body}"
    );
    assert!(
        items[0].contains("](http://127.0.0.1:8080/threads/10)"),
        "{body}"
    );
    assert!(items[0].starts_with("- 2023-11-14 22:13 UTC · "), "{body}");
    assert!(
        items[1].contains("bob@x.com") && items[1].contains("/threads/30)"),
        "{body}"
    );
    assert!(!body.contains("subject 20"), "other project leaks: {body}");
}

#[tokio::test]
async fn timeline_export_skips_trashed_and_404s_for_unknown_projects() {
    let c = ctx();
    create(&c, "Acme").await;
    add(
        &c.state,
        10,
        Container::Done,
        "alice@x.com",
        &["Projects/Acme"],
    );
    c.state
        .db
        .with_conn(|conn| {
            conn.execute("UPDATE threads SET trashed_at = 1 WHERE gm_thrid = 10", [])?;
            Ok(())
        })
        .unwrap();
    let (st, _, body) = export(&c.app, "/projects/export.md?p=Acme").await;
    assert_eq!(st, StatusCode::OK);
    assert!(!body.contains("subject 10"), "{body}");
    let (st, _, _) = export(&c.app, "/projects/export.md?p=Nope").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

/// `(status, content-type + content-disposition, body)`.
async fn export(app: &Router, uri: &str) -> (StatusCode, String, String) {
    let req = Request::builder()
        .uri(uri)
        .header(header::COOKIE, cookie())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let h = format!(
        "{} {}",
        res.headers()
            .get(header::CONTENT_TYPE)
            .map_or("", |v| v.to_str().unwrap()),
        res.headers()
            .get(header::CONTENT_DISPOSITION)
            .map_or("", |v| v.to_str().unwrap()),
    );
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, h, String::from_utf8_lossy(&b).into_owned())
}

/// Attachment rows on stored message `n`.
fn attach(s: &AppState, n: i64, names: &[&str]) {
    let list: Vec<_> = names
        .iter()
        .map(|f| email_server::imap::parse::AttachmentMeta {
            filename: f.to_string(),
            content_type: "application/pdf".into(),
            size: 2048,
            ..Default::default()
        })
        .collect();
    s.db.with_conn(|c| email_server::db::attachments::set(c, n, &list))
        .unwrap();
}

#[tokio::test]
async fn project_files_are_newest_first_with_sender_and_only_of_that_project() {
    let c = ctx();
    create(&c, "Acme").await;
    create(&c, "Beta").await;
    let acme: &[&str] = &["Projects/Acme"];
    add(&c.state, 1, Container::Done, "ann@x.com", acme);
    add(&c.state, 2, Container::NeedsAnswer, "Me@A.com", acme);
    add(
        &c.state,
        3,
        Container::Done,
        "bob@x.com",
        &["Projects/Beta"],
    );
    add(&c.state, 4, Container::Done, "cy@x.com", acme);
    attach(&c.state, 1, &["old-a.pdf", "old-b.pdf"]);
    attach(&c.state, 2, &["new.pdf"]);
    attach(&c.state, 3, &["beta.pdf"]);
    attach(&c.state, 4, &["trashed.pdf"]);
    count(
        &c.state,
        "UPDATE threads SET trashed_at = 1 WHERE gm_thrid = 4 RETURNING 1",
    );

    let (st, h) = html(&c.app, "/view/project/files?p=acme").await;
    assert_eq!(st, StatusCode::OK, "{h}");
    let pos = |n: &str| h.find(n).unwrap_or_else(|| panic!("{n} missing: {h}"));
    assert!(pos("new.pdf") < pos("old-a.pdf") && pos("old-a.pdf") < pos("old-b.pdf"));
    assert!(!h.contains("beta.pdf") && !h.contains("trashed.pdf"), "{h}");
    assert!(
        h.contains(r#"href="/messages/1/attachments/1" download"#),
        "{h}"
    );
    assert!(h.contains(r#"hx-get="/threads/2""#), "{h}");
    assert!(h.contains("ann@x.com") && h.contains(">You<"), "{h}");
    assert!(h.contains("2 KB") && !h.contains("proj-files-more"), "{h}");

    let (_, page) = html(&c.app, "/projects?p=Acme").await;
    assert!(
        page.contains(r#"data-proj-tab="files""#) && page.contains("Files 3"),
        "{page}"
    );
    assert!(
        page.contains(r#"hx-get="/view/project/files?p=Acme""#),
        "{page}"
    );

    let (_, empty) = html(&c.app, "/view/project/files?p=Beta").await;
    assert!(empty.contains("beta.pdf"), "{empty}");
    create(&c, "Gamma").await;
    let (_, empty) = html(&c.app, "/view/project/files?p=Gamma").await;
    assert!(empty.contains("No files in this project yet"), "{empty}");
    assert_eq!(
        html(&c.app, "/view/project/files?p=nope").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn project_files_page_by_100() {
    let c = ctx();
    create(&c, "Acme").await;
    add(
        &c.state,
        1,
        Container::Done,
        "ann@x.com",
        &["Projects/Acme"],
    );
    let names: Vec<String> = (0..101).map(|i| format!("f{i:03}.pdf")).collect();
    attach(
        &c.state,
        1,
        &names.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    let (_, h) = html(&c.app, "/view/project/files?p=Acme").await;
    assert_eq!(h.matches(r#"class="proj-file""#).count(), 100);
    assert!(
        h.contains(r#"hx-get="/view/project/files?p=Acme&amp;offset=100""#),
        "{h}"
    );
    let (_, h) = html(&c.app, "/view/project/files?p=Acme&offset=100").await;
    assert_eq!(h.matches(r#"class="proj-file""#).count(), 1);
    assert!(
        h.contains("f100.pdf") && !h.contains("proj-files-more"),
        "{h}"
    );
}
