//! Smoke test for the fake Gmail IMAP server used by the queue tests.

#[path = "imap_queue/fake.rs"]
mod fake;

use std::time::Duration;

use email_server::imap::client::{self, FETCH_FLAGS, FETCH_FULL, ImapClient};

const RAW: &[u8] = b"Message-ID: <a@b.example>\r\nSubject: hi\r\nFrom: x@y.example\r\n\r\nbody\r\n";

#[tokio::test]
async fn fake_serves_the_client_and_injects_faults() {
    let fake = fake::Fake::start().await;
    fake.add_message(1, 101, 201, &["\\Inbox", "c/feed"], RAW);
    let c = ImapClient::plain("127.0.0.1", fake.port(), "me@example.com");
    let mut s = c.connect("pw").await.expect("login");
    assert_eq!(fake.logins(), vec!["me@example.com"]);
    assert!(fake.commands().iter().all(|c| !c.contains("pw")));

    let boxes = client::list_mailboxes(&mut s).await.expect("list");
    assert!(
        boxes
            .iter()
            .any(|(n, a)| n == fake::ALL_MAIL && a.contains(&"\\All".to_string()))
    );
    let mb = s.select_condstore(fake::ALL_MAIL).await.expect("select");
    assert_eq!(mb.uid_validity, Some(1));
    assert!(mb.highest_modseq.is_some());

    let got = client::uid_fetch(&mut s, "1", FETCH_FULL)
        .await
        .expect("fetch");
    assert_eq!(got.len(), 1);
    let m = &got[0];
    assert_eq!((m.uid, m.gm_msgid, m.gm_thrid), (1, 101, 201));
    assert_eq!(m.labels, vec!["\\Inbox", "c/feed"]);
    assert_eq!(m.raw.as_deref(), Some(RAW));
    assert!(m.internal_date.is_some());

    let capped = client::uid_fetch_capped(&mut s, &[1], FETCH_FULL)
        .await
        .expect("capped");
    assert_eq!(capped[0].raw.as_deref(), Some(RAW));

    client::store_labels(&mut s, &[1], &["Work".into()], &["c/feed".into()])
        .await
        .expect("store");
    assert_eq!(fake.stores().len(), 2);
    assert!(fake.stores()[0].starts_with("UID STORE 1 +X-GM-LABELS"));
    let after = client::uid_fetch(
        &mut s,
        "1",
        "(UID FLAGS X-GM-MSGID X-GM-THRID X-GM-LABELS MODSEQ) (CHANGEDSINCE 1)",
    )
    .await
    .expect("changed");
    assert_eq!(after[0].labels, vec!["\\Inbox", "Work"]);
    assert!(after[0].modseq.is_some());

    fake.reject_store_matching(Some("\\Seen".into()));
    let err = client::store_flags(&mut s, &[1], &["\\Seen".into()], &[])
        .await
        .unwrap_err();
    assert!(
        !email_server::imap::sync::is_connection_error(&err),
        "{err:#}"
    );
    fake.reject_store_matching(None);
    let _ = client::uid_fetch(&mut s, "1", FETCH_FLAGS)
        .await
        .expect("still usable");

    let new = client::uid_search(&mut s, "UID 2:*").await.expect("search");
    assert_eq!(new, vec![1]);

    let mut idle = s.idle();
    idle.init().await.expect("idle");
    fake.push_exists();
    let (fut, _stop) = idle.wait_with_timeout(Duration::from_secs(2));
    let resp = fut.await.expect("idle wait");
    assert!(matches!(
        resp,
        async_imap::extensions::idle::IdleResponse::NewData(_)
    ));
    let mut s = idle.done().await.expect("done");

    fake.go_silent();
    let noop = tokio::time::timeout(Duration::from_secs(1), s.noop()).await;
    assert!(noop.is_err(), "NOOP should hang on a silent server");

    // A new connection works again.
    let mut s2 = c.connect("pw").await.expect("reconnect");
    s2.noop().await.expect("noop");
    assert_eq!(fake.connections(), 2);
    fake.drop_all();
    // async-imap's NOOP returns Ok on EOF, so probe with a FETCH.
    let r = tokio::time::timeout(
        Duration::from_secs(1),
        client::uid_fetch(&mut s2, "1", FETCH_FLAGS),
    )
    .await
    .expect("no hang after drop_all");
    let err = r.expect_err("dropped connection errors");
    assert!(
        email_server::imap::sync::is_connection_error(&err),
        "{err:#}"
    );
}
