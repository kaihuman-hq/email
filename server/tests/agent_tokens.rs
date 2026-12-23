//! WP-A security tests: code exchange, refresh rotation and reuse (plan 2.3), access tokens,
//! personal tokens, storage scan. Clock passed in.

use email_server::agent::contract::Scope;
use email_server::agent::tokens::{self, Refused};
use email_server::db::Db;
use email_server::db::agent_auth::{self as store, CodeRow, GrantRow};

const RES: &str = "https://mail.example/mcp";
const RED: &str = "https://claude.ai/api/mcp/auth_callback";
const T0: i64 = 1_800_000_000;
const VERIFIER: &str = "verifier-0123456789-0123456789-0123456789-abcdef";

fn db() -> Db {
    Db::open_in_memory().unwrap()
}

fn grant(db: &Db, id: &str, client: &str, life: i64) {
    db.with_conn(|c| {
        store::insert_grant(
            c,
            &GrantRow {
                id: id.into(),
                client_id: Some(client.into()),
                personal: false,
                name: "Claude".into(),
                scopes: "mail.search mail.read".into(),
                net: "any".into(),
                created_at: T0,
                expires_at: T0 + life,
                last_used_at: None,
                revoked_at: None,
                suspended_at: None,
            },
        )
    })
    .unwrap();
}

/// A code for grant `g` of client `c1`; returns the raw code.
fn code(db: &Db, g: &str) -> String {
    let raw = tokens::new_raw("");
    db.with_conn(|c| {
        store::insert_code(
            c,
            &tokens::hash(&raw),
            &CodeRow {
                grant_id: g.into(),
                client_id: "c1".into(),
                redirect_uri: RED.into(),
                challenge: tokens::s256(VERIFIER),
                resource: RES.into(),
                expires_at: T0 + 60,
                used_at: None,
            },
        )
    })
    .unwrap();
    raw
}

fn exchange(
    db: &Db,
    client: &str,
    code: &str,
    ver: &str,
    red: &str,
    res: Option<&str>,
    now: i64,
) -> Result<tokens::Pair, Refused> {
    db.with_conn(|c| tokens::exchange_code(c, client, code, ver, red, res, now))
        .unwrap()
}

fn refresh(db: &Db, raw: &str, now: i64) -> Result<tokens::Pair, Refused> {
    db.with_conn(|c| tokens::refresh(c, "c1", raw, None, now))
        .unwrap()
}

fn bearer_ok(db: &Db, raw: &str, now: i64) -> bool {
    db.with_conn(|c| tokens::lookup_bearer(c, raw, now))
        .unwrap()
        .is_some_and(|g| g.live(now))
}

fn revoked(db: &Db, g: &str) -> bool {
    db.with_conn(|c| store::get_grant(c, g))
        .unwrap()
        .unwrap()
        .revoked_at
        .is_some()
}

fn setup() -> (Db, tokens::Pair) {
    let db = db();
    grant(&db, "g1", "c1", 7 * 86400);
    let raw = code(&db, "g1");
    let p = exchange(&db, "c1", &raw, VERIFIER, RED, Some(RES), T0 + 5).unwrap();
    (db, p)
}

#[test]
fn code_exchange_checks_every_binding() {
    let db = db();
    grant(&db, "g1", "c1", 86400);
    // Each refusal burns its own code; the grant survives the first use of each.
    let cases: [(&str, &str, &str, Option<&str>, i64); 5] = [
        ("c2", VERIFIER, RED, Some(RES), T0), // code of another client
        (
            "c1",
            "wrong-verifier-wrong-verifier-wrong-verifier-x",
            RED,
            Some(RES),
            T0,
        ), // wrong verifier
        (
            "c1",
            VERIFIER,
            "https://claude.com/api/mcp/auth_callback",
            Some(RES),
            T0,
        ), // wrong redirect
        ("c1", VERIFIER, RED, Some("https://mail.example/mcp/"), T0), // wrong resource
        ("c1", VERIFIER, RED, Some(RES), T0 + 61), // expired (61 s)
    ];
    for (i, (cl, ver, red, res, now)) in cases.iter().enumerate() {
        let raw = code(&db, "g1");
        assert_eq!(
            exchange(&db, cl, &raw, ver, red, *res, *now).err(),
            Some(Refused::InvalidGrant),
            "case {i}"
        );
    }
    assert!(!revoked(&db, "g1"));
    let raw = code(&db, "g1");
    // Another client's attempt does not spend the code.
    assert_eq!(
        exchange(&db, "c2", &raw, VERIFIER, RED, Some(RES), T0).err(),
        Some(Refused::InvalidGrant)
    );
    assert!(exchange(&db, "c1", &raw, VERIFIER, RED, Some(RES), T0 + 59).is_ok());
}

#[test]
fn code_used_twice_revokes_the_grant() {
    let db = db();
    grant(&db, "g1", "c1", 86400);
    let raw = code(&db, "g1");
    let p = exchange(&db, "c1", &raw, VERIFIER, RED, Some(RES), T0).unwrap();
    assert!(bearer_ok(&db, &p.access, T0 + 1));
    let again = exchange(&db, "c1", &raw, VERIFIER, RED, Some(RES), T0 + 2);
    assert!(matches!(again, Err(Refused::Reuse { .. })), "{again:?}");
    assert!(revoked(&db, "g1"));
    assert!(!bearer_ok(&db, &p.access, T0 + 3));
    assert!(refresh(&db, &p.refresh, T0 + 3).is_err());
}

#[test]
fn unknown_code_is_invalid_grant() {
    let db = db();
    assert_eq!(
        exchange(&db, "c1", "nope", VERIFIER, RED, Some(RES), T0).err(),
        Some(Refused::InvalidGrant)
    );
}

#[test]
fn refresh_rotates() {
    let (db, p) = setup();
    assert!(p.access.starts_with("kma_") && p.refresh.starts_with("kmr_"));
    assert_eq!(p.expires_in, 600);
    let p2 = refresh(&db, &p.refresh, T0 + 100).unwrap();
    assert_ne!(p2.refresh, p.refresh);
    let p3 = refresh(&db, &p2.refresh, T0 + 200).unwrap();
    let p4 = refresh(&db, &p3.refresh, T0 + 300).unwrap();
    assert!(bearer_ok(&db, &p4.access, T0 + 301));
    assert!(!revoked(&db, "g1"));
}

#[test]
fn lost_answer_within_30_s_gets_one_s2_then_third_use_revokes() {
    let (db, p) = setup();
    let s1 = refresh(&db, &p.refresh, T0 + 100).unwrap();
    let s2 = refresh(&db, &p.refresh, T0 + 129).unwrap();
    assert_ne!(s1.refresh, s2.refresh);
    assert!(!revoked(&db, "g1"));
    // Third use of the same token: revoke.
    let third = refresh(&db, &p.refresh, T0 + 129);
    assert!(matches!(third, Err(Refused::Reuse { .. })), "{third:?}");
    assert!(revoked(&db, "g1"));
    assert!(!bearer_ok(&db, &s2.access, T0 + 130));
}

#[test]
fn reuse_after_30_s_revokes() {
    let (db, p) = setup();
    let s1 = refresh(&db, &p.refresh, T0 + 100).unwrap();
    let late = refresh(&db, &p.refresh, T0 + 131);
    assert!(
        matches!(late, Err(Refused::Reuse { ref grant_id }) if grant_id == "g1"),
        "{late:?}"
    );
    assert!(revoked(&db, "g1"));
    assert!(!bearer_ok(&db, &s1.access, T0 + 132));
}

#[test]
fn first_refresh_of_s2_kills_s1_and_vice_versa() {
    let (db, p) = setup();
    let s1 = refresh(&db, &p.refresh, T0 + 100).unwrap();
    let s2 = refresh(&db, &p.refresh, T0 + 110).unwrap();
    // S2 used first: S1 dies (its access token too).
    assert!(refresh(&db, &s2.refresh, T0 + 120).is_ok());
    assert!(!bearer_ok(&db, &s1.access, T0 + 121));
    assert!(refresh(&db, &s1.refresh, T0 + 122).is_err());
    assert!(revoked(&db, "g1"), "a killed sibling used later is reuse");

    let (db, p) = setup();
    let s1 = refresh(&db, &p.refresh, T0 + 100).unwrap();
    let s2 = refresh(&db, &p.refresh, T0 + 110).unwrap();
    assert!(refresh(&db, &s1.refresh, T0 + 120).is_ok());
    assert!(!bearer_ok(&db, &s2.access, T0 + 121));
    assert!(refresh(&db, &s2.refresh, T0 + 122).is_err());
}

#[test]
fn s2_is_refused_once_s1_was_used() {
    let (db, p) = setup();
    let s1 = refresh(&db, &p.refresh, T0 + 100).unwrap();
    refresh(&db, &s1.refresh, T0 + 105).unwrap();
    assert!(matches!(
        refresh(&db, &p.refresh, T0 + 110),
        Err(Refused::Reuse { .. })
    ));
    assert!(revoked(&db, "g1"));
}

#[test]
fn refresh_idle_7_days_and_grant_end() {
    let (db, p) = setup();
    assert_eq!(
        refresh(&db, &p.refresh, T0 + 5 + 7 * 86400 + 1).err(),
        Some(Refused::InvalidGrant)
    );
    // Grant end beats the idle window: a 1-day grant.
    let db = self::db();
    grant(&db, "g2", "c1", 86400);
    let raw = code(&db, "g2");
    let p = exchange(&db, "c1", &raw, VERIFIER, RED, Some(RES), T0).unwrap();
    assert_eq!(
        refresh(&db, &p.refresh, T0 + 86400).err(),
        Some(Refused::InvalidGrant)
    );
    assert!(!bearer_ok(&db, &p.access, T0 + 86400));
}

#[test]
fn refresh_of_another_client_or_unknown_token_is_refused() {
    let (db, p) = setup();
    let other = db
        .with_conn(|c| tokens::refresh(c, "c2", &p.refresh, None, T0 + 10))
        .unwrap();
    assert_eq!(other.err(), Some(Refused::InvalidGrant));
    assert_eq!(
        refresh(&db, "kmr_nope", T0 + 10).err(),
        Some(Refused::InvalidGrant)
    );
    // An access token is not a refresh token.
    assert_eq!(
        refresh(&db, &p.access, T0 + 10).err(),
        Some(Refused::InvalidGrant)
    );
}

#[test]
fn scope_can_only_shrink() {
    let (db, p) = setup();
    let wide = db
        .with_conn(|c| {
            tokens::refresh(
                c,
                "c1",
                &p.refresh,
                Some(&[Scope::MailSearch, Scope::OrganizeWrite]),
                T0 + 10,
            )
        })
        .unwrap();
    assert_eq!(wide.err(), Some(Refused::InvalidScope));
    let narrow = db
        .with_conn(|c| tokens::refresh(c, "c1", &p.refresh, Some(&[Scope::MailSearch]), T0 + 11))
        .unwrap()
        .unwrap();
    assert_eq!(narrow.scopes, vec![Scope::MailSearch]);
    let g = db
        .with_conn(|c| tokens::lookup_bearer(c, &narrow.access, T0 + 12))
        .unwrap()
        .unwrap();
    assert_eq!(g.scopes, "mail.search");
}

#[test]
fn access_token_expires_after_600_s() {
    let (db, p) = setup();
    assert!(bearer_ok(&db, &p.access, T0 + 5 + 599));
    assert!(!bearer_ok(&db, &p.access, T0 + 5 + 601));
    // A refresh token is not an access token.
    assert!(!bearer_ok(&db, &p.refresh, T0 + 6));
}

/// A personal token's allow list (one address).
const NET: &str = "cidr:160.79.104.10/32";

#[test]
fn personal_token_scopes_are_limited_at_creation() {
    let db = db();
    for bad in [Scope::SendRequest, Scope::OrganizeWrite] {
        let r = db
            .with_conn(|c| tokens::create_personal(c, "cli", &[Scope::MailRead, bad], NET, 7, T0))
            .unwrap();
        assert!(r.is_err(), "{bad:?}");
    }
    for days in [0, 8, 31] {
        let r = db
            .with_conn(|c| tokens::create_personal(c, "cli", &[Scope::MailRead], NET, days, T0))
            .unwrap();
        assert!(r.is_err(), "{days}");
    }
    // Network: never "any"; an allow list must be in its stored (normalized) form.
    for net in [
        "any",
        "",
        "other",
        "cidr:",
        "cidr:0.0.0.0/0",
        "cidr:160.79.104.10",
    ] {
        let r = db
            .with_conn(|c| tokens::create_personal(c, "cli", &[Scope::MailRead], net, 1, T0))
            .unwrap();
        assert_eq!(r, Err("net"), "{net}");
    }
    for net in ["anthropic", NET, "cidr:203.0.113.0/24,2001:db8::/48"] {
        let r = db
            .with_conn(|c| tokens::create_personal(c, "cli", &[Scope::MailRead], net, 7, T0))
            .unwrap();
        assert!(r.is_ok(), "{net}");
    }
    let (gid, tok) = db
        .with_conn(|c| {
            tokens::create_personal(c, "cli", &[Scope::MailRead, Scope::DraftsWrite], NET, 1, T0)
        })
        .unwrap()
        .unwrap();
    assert!(tok.starts_with("kmp_"));
    assert_eq!(gid.len(), 16);
    assert!(bearer_ok(&db, &tok, T0 + 86399));
    assert!(!bearer_ok(&db, &tok, T0 + 86400));
}

#[test]
fn no_raw_secret_in_any_table() {
    let (db, p) = setup();
    let s1 = refresh(&db, &p.refresh, T0 + 10).unwrap();
    let (_, personal) = db
        .with_conn(|c| tokens::create_personal(c, "cli", &[Scope::MailRead], NET, 1, T0))
        .unwrap()
        .unwrap();
    let (client, secret) = db
        .with_conn(|c| {
            email_server::agent::clients::create(c, "Claude", &[RED.to_string()], "any", T0)
        })
        .unwrap();
    assert!(secret.starts_with("kms_"));
    let raws = [p.access, p.refresh, s1.access, s1.refresh, personal, secret];
    let dump = dump_all(&db);
    assert!(dump.contains(&client.id), "scan sees the tables");
    for r in raws {
        assert!(!dump.contains(&r), "raw secret stored: {r}");
        assert!(!dump.contains(&r[4..]), "raw secret body stored");
    }
}

/// Every text value of every table, one per line.
pub fn dump_all(db: &Db) -> String {
    db.with_conn(|c| {
        let tables: Vec<String> = c
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut out = String::new();
        for t in tables {
            let mut st = c.prepare(&format!("SELECT * FROM \"{t}\""))?;
            let n = st.column_count();
            let mut rows = st.query([])?;
            while let Some(r) = rows.next()? {
                for i in 0..n {
                    if let Ok(rusqlite::types::ValueRef::Text(b)) = r.get_ref(i) {
                        out.push_str(&String::from_utf8_lossy(b));
                        out.push('\n');
                    }
                }
            }
        }
        Ok(out)
    })
    .unwrap()
}
