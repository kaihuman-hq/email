//! Paired phones (WP-S2, migration 041) and their pairing codes.
//!
//! A device authenticates with a 256-bit Bearer token; only its SHA-256 (`id_hash`) is
//! stored, like session ids. Idle limit [`IDLE_SECS`] on `last_seen`, rewritten at most once
//! per [`TOUCH_SECS`]. Pairing codes: [`CODE_LEN`] characters of [`CODE_ALPHABET`], one live
//! code at a time, [`PAIR_SECS`] valid, single use, void after [`PAIR_TRIES`] wrong tries;
//! stored only as `auth_kv` key `pair:<sha256 of the code>`, value `<tries>|<expires>`.

use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{Connection, OptionalExtension, params};

use super::DbResult;
use super::auth::{kv_delete, kv_set};

/// A device unused this long is gone.
pub const IDLE_SECS: i64 = 90 * 24 * 3600;
/// `last_seen` is rewritten at most once per this many seconds.
pub const TOUCH_SECS: i64 = 60;
/// Lifetime of a pairing code.
pub const PAIR_SECS: i64 = 600;
/// Wrong tries that void the live code.
pub const PAIR_TRIES: u32 = 5;
/// `auth_kv` gate key for `POST /api/v1/pair` (`auth::attempt_gate`, 1/s).
pub const PAIR_GATE: &str = "pair_attempt_at";
/// Code characters: no 0 / O / 1 / I / L.
pub const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
pub const CODE_LEN: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRow {
    pub id_hash: String,
    pub device_id: String,
    pub label: String,
    pub created: i64,
    pub last_seen: i64,
    pub apns_token: Option<String>,
    pub apns_env: String,
    pub hide_content: bool,
    pub last_push_error: Option<String>,
    pub last_push_at: Option<i64>,
}

/// A device that can get pushes (has an APNs token).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushTarget {
    pub id_hash: String,
    pub apns_token: String,
    /// `sandbox` or `production`.
    pub apns_env: String,
    pub hide_content: bool,
}

const COLS: &str = "id_hash, device_id, label, created, last_seen, apns_token, apns_env, \
                    hide_content, last_push_error, last_push_at";

fn row_from(r: &rusqlite::Row<'_>) -> rusqlite::Result<DeviceRow> {
    Ok(DeviceRow {
        id_hash: r.get(0)?,
        device_id: r.get(1)?,
        label: r.get(2)?,
        created: r.get(3)?,
        last_seen: r.get(4)?,
        apns_token: r.get(5)?,
        apns_env: r.get(6)?,
        hide_content: r.get(7)?,
        last_push_error: r.get(8)?,
        last_push_at: r.get(9)?,
    })
}

/// New device; `last_seen = created`. Errors (constraint) on a duplicate hash or id.
pub fn insert(
    conn: &Connection,
    id_hash: &str,
    device_id: &str,
    label: &str,
    now: i64,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO devices (id_hash, device_id, label, created, last_seen)
         VALUES (?1, ?2, ?3, ?4, ?4)",
        params![id_hash, device_id, label, now],
    )?;
    Ok(())
}

/// The live device of a token hash (`last_seen` refreshed at most once per [`TOUCH_SECS`]),
/// or `None`. An idle-expired row is deleted.
pub fn lookup(conn: &Connection, id_hash: &str, now: i64) -> DbResult<Option<DeviceRow>> {
    let row = conn
        .query_row(
            &format!("SELECT {COLS} FROM devices WHERE id_hash = ?1"),
            [id_hash],
            row_from,
        )
        .optional()?;
    let Some(row) = row else { return Ok(None) };
    if row.last_seen + IDLE_SECS <= now {
        delete(conn, id_hash)?;
        return Ok(None);
    }
    conn.execute(
        "UPDATE devices SET last_seen = ?2 WHERE id_hash = ?1 AND last_seen <= ?2 - ?3",
        params![id_hash, now, TOUCH_SECS],
    )?;
    Ok(Some(row))
}

/// Live devices, newest first.
pub fn list(conn: &Connection, now: i64) -> DbResult<Vec<DeviceRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLS} FROM devices WHERE last_seen + ?2 > ?1 ORDER BY created DESC, device_id"
    ))?;
    let rows = stmt.query_map(params![now, IDLE_SECS], row_from)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Remove a device by its public id (`/security` Revoke).
pub fn revoke(conn: &Connection, device_id: &str) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM devices WHERE device_id = ?1", [device_id])? > 0)
}

/// Remove a device by token hash (`DELETE /api/v1/device`, idle expiry).
pub fn delete(conn: &Connection, id_hash: &str) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM devices WHERE id_hash = ?1", [id_hash])? > 0)
}

/// Set the given fields; `None` keeps a field. `apns_token = Some("")` clears the token. A
/// new token clears `last_push_error`. The caller validates (hex, env enum).
pub fn update(
    conn: &Connection,
    id_hash: &str,
    apns_token: Option<&str>,
    apns_env: Option<&str>,
    hide_content: Option<bool>,
) -> DbResult<bool> {
    let n = conn.execute(
        "UPDATE devices SET
           apns_token = CASE WHEN ?2 IS NULL THEN apns_token WHEN ?2 = '' THEN NULL ELSE ?2 END,
           last_push_error = CASE WHEN ?2 IS NULL THEN last_push_error ELSE NULL END,
           apns_env = COALESCE(?3, apns_env),
           hide_content = COALESCE(?4, hide_content)
         WHERE id_hash = ?1",
        params![id_hash, apns_token, apns_env, hide_content],
    )?;
    Ok(n > 0)
}

/// Devices with an APNs token (the push dispatcher's list).
pub fn push_targets(conn: &Connection) -> DbResult<Vec<PushTarget>> {
    let mut stmt = conn.prepare(
        "SELECT id_hash, apns_token, apns_env, hide_content FROM devices
         WHERE apns_token IS NOT NULL AND apns_token <> '' ORDER BY created, id_hash",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PushTarget {
            id_hash: r.get(0)?,
            apns_token: r.get(1)?,
            apns_env: r.get(2)?,
            hide_content: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// APNs said the token is gone (410): forget it, keep the device.
pub fn drop_apns_token(conn: &Connection, id_hash: &str) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE devices SET apns_token = NULL WHERE id_hash = ?1",
        [id_hash],
    )? > 0)
}

/// Record a push attempt: `err = None` clears the last error.
pub fn mark_push(conn: &Connection, id_hash: &str, now: i64, err: Option<&str>) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE devices SET last_push_at = ?2, last_push_error = ?3 WHERE id_hash = ?1",
        params![id_hash, now, err],
    )? > 0)
}

// ---------------------------------------------------------------- pairing codes

fn sha256_hex(s: &str) -> String {
    digest(&SHA256, s.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Upper case, spaces and dashes removed.
pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_uppercase)
        .collect()
}

fn random_code() -> String {
    let rng = SystemRandom::new();
    let n = CODE_ALPHABET.len();
    // Rejection sampling: bytes past the last full multiple of the alphabet are dropped.
    let cap = (256 / n * n) as u8;
    let mut out = String::with_capacity(CODE_LEN);
    let mut buf = [0u8; 16];
    while out.len() < CODE_LEN {
        rng.fill(&mut buf).expect("system randomness unavailable");
        for &b in &buf {
            if b < cap && out.len() < CODE_LEN {
                out.push(CODE_ALPHABET[b as usize % n] as char);
            }
        }
    }
    out
}

/// `(key, tries, expires)` of every stored code (normally at most one).
fn stored_codes(conn: &Connection) -> DbResult<Vec<(String, u32, i64)>> {
    // `pair:` .. `pair;` is exactly the prefix range (';' follows ':').
    let mut stmt =
        conn.prepare("SELECT key, value FROM auth_kv WHERE key >= 'pair:' AND key < 'pair;'")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (k, v) = row?;
        let (t, e) = v.split_once('|').unwrap_or(("99", "0"));
        out.push((k, t.parse().unwrap_or(PAIR_TRIES), e.parse().unwrap_or(0)));
    }
    Ok(out)
}

/// A new pairing code valid from `now` for [`PAIR_SECS`]; every older code is void.
/// Returns the plain code (shown once, never stored) and its expiry.
pub fn new_pair_code(conn: &mut Connection, now: i64) -> DbResult<(String, i64)> {
    let code = random_code();
    let expires = now + PAIR_SECS;
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM auth_kv WHERE key >= 'pair:' AND key < 'pair;'",
        [],
    )?;
    kv_set(
        &tx,
        &format!("pair:{}", sha256_hex(&code)),
        &format!("0|{expires}"),
    )?;
    tx.commit()?;
    Ok((code, expires))
}

/// Use a code: true (and the code is gone) when it is the live one. A wrong code costs the
/// live code one try; the [`PAIR_TRIES`]th wrong try voids it. Expired codes are dropped.
/// The match is a lookup by SHA-256, so no character-wise compare of the code happens.
pub fn take_pair_code(conn: &Connection, code: &str, now: i64) -> DbResult<bool> {
    let key = format!("pair:{}", sha256_hex(&normalize_code(code)));
    let mut hit = false;
    let mut live = Vec::new();
    for (k, tries, exp) in stored_codes(conn)? {
        if exp <= now || tries >= PAIR_TRIES {
            kv_delete(conn, &k)?;
        } else if k == key {
            kv_delete(conn, &k)?;
            hit = true;
        } else {
            live.push((k, tries, exp));
        }
    }
    if !hit {
        for (k, tries, exp) in live {
            let tries = tries + 1;
            if tries >= PAIR_TRIES {
                kv_delete(conn, &k)?;
            } else {
                kv_set(conn, &k, &format!("{tries}|{exp}"))?;
            }
        }
    }
    Ok(hit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        super::super::migrate(&mut c).unwrap();
        c
    }

    #[test]
    fn insert_lookup_touch_and_idle_expiry() {
        let c = conn();
        insert(&c, "h1", "d1", "iPhone", 1000).unwrap();
        assert!(insert(&c, "h1", "d2", "x", 1000).is_err(), "hash unique");
        assert!(
            insert(&c, "h2", "d1", "x", 1000).is_err(),
            "device_id unique"
        );
        let d = lookup(&c, "h1", 1059).unwrap().unwrap();
        assert_eq!((d.device_id.as_str(), d.label.as_str()), ("d1", "iPhone"));
        assert_eq!((d.apns_env.as_str(), d.hide_content), ("production", false));
        assert_eq!(lookup(&c, "h1", 1059).unwrap().unwrap().last_seen, 1000);
        lookup(&c, "h1", 1060).unwrap();
        assert_eq!(lookup(&c, "h1", 1061).unwrap().unwrap().last_seen, 1060);
        assert!(lookup(&c, "nope", 1061).unwrap().is_none());
        assert!(lookup(&c, "h1", 1060 + IDLE_SECS).unwrap().is_none());
        assert!(list(&c, 0).unwrap().is_empty(), "idle row deleted");
    }

    #[test]
    fn list_revoke_delete() {
        let c = conn();
        insert(&c, "a", "da", "A", 10).unwrap();
        insert(&c, "b", "db", "B", 20).unwrap();
        insert(&c, "old", "dold", "Old", 0).unwrap();
        let ids: Vec<_> = list(&c, IDLE_SECS + 5)
            .unwrap()
            .into_iter()
            .map(|d| d.device_id)
            .collect();
        assert_eq!(ids, ["db", "da"], "idle hidden, newest first");
        assert!(revoke(&c, "da").unwrap());
        assert!(!revoke(&c, "da").unwrap());
        assert!(delete(&c, "b").unwrap());
        assert!(!delete(&c, "b").unwrap());
    }

    #[test]
    fn update_push_targets_and_marks() {
        let c = conn();
        insert(&c, "a", "da", "A", 10).unwrap();
        insert(&c, "b", "db", "B", 20).unwrap();
        assert!(push_targets(&c).unwrap().is_empty());
        assert!(update(&c, "a", Some("abcd"), Some("sandbox"), Some(true)).unwrap());
        assert!(!update(&c, "zz", None, None, None).unwrap());
        let t = push_targets(&c).unwrap();
        assert_eq!(
            t,
            [PushTarget {
                id_hash: "a".into(),
                apns_token: "abcd".into(),
                apns_env: "sandbox".into(),
                hide_content: true,
            }]
        );
        // None keeps a field.
        update(&c, "a", None, None, Some(false)).unwrap();
        let t = &push_targets(&c).unwrap()[0];
        assert_eq!((t.apns_token.as_str(), t.hide_content), ("abcd", false));
        assert!(
            update(&c, "a", None, Some("dev"), None).is_err(),
            "env check"
        );

        assert!(mark_push(&c, "a", 50, Some("BadDeviceToken")).unwrap());
        let d = lookup(&c, "a", 60).unwrap().unwrap();
        assert_eq!(
            (d.last_push_at, d.last_push_error.as_deref()),
            (Some(50), Some("BadDeviceToken"))
        );
        mark_push(&c, "a", 70, None).unwrap();
        assert_eq!(lookup(&c, "a", 80).unwrap().unwrap().last_push_error, None);
        mark_push(&c, "a", 90, Some("x")).unwrap();
        update(&c, "a", Some("beef"), None, None).unwrap();
        assert_eq!(
            lookup(&c, "a", 95).unwrap().unwrap().last_push_error,
            None,
            "new token clears the error"
        );
        assert!(drop_apns_token(&c, "a").unwrap());
        assert!(push_targets(&c).unwrap().is_empty());
        update(&c, "b", Some("ff"), None, None).unwrap();
        update(&c, "b", Some(""), None, None).unwrap();
        assert!(push_targets(&c).unwrap().is_empty(), "empty clears");
    }

    #[test]
    fn codes_use_the_alphabet() {
        let ok = |s: &str| s.len() == CODE_LEN && s.bytes().all(|b| CODE_ALPHABET.contains(&b));
        for _ in 0..200 {
            assert!(ok(&random_code()));
        }
        for b in b"0O1IL" {
            assert!(!CODE_ALPHABET.contains(b));
        }
        assert_eq!(normalize_code(" abcd-efgh "), "ABCDEFGH");
    }

    #[test]
    fn code_single_use_expiry_and_tries() {
        let mut c = conn();
        let (code, exp) = new_pair_code(&mut c, 100).unwrap();
        assert_eq!(exp, 100 + PAIR_SECS);
        let stored: String = c
            .query_row(
                "SELECT key || value FROM auth_kv WHERE key LIKE 'pair:%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!stored.contains(&code), "only the hash is stored");
        assert!(take_pair_code(&c, &code.to_lowercase(), 101).unwrap());
        assert!(!take_pair_code(&c, &code, 101).unwrap(), "single use");

        let (code, _) = new_pair_code(&mut c, 100).unwrap();
        assert!(
            !take_pair_code(&c, &code, 100 + PAIR_SECS).unwrap(),
            "expired"
        );

        let (old, _) = new_pair_code(&mut c, 100).unwrap();
        let (code, _) = new_pair_code(&mut c, 100).unwrap();
        assert!(!take_pair_code(&c, &old, 101).unwrap(), "replaced");
        for _ in 1..PAIR_TRIES - 1 {
            assert!(!take_pair_code(&c, "WRONG", 101).unwrap());
        }
        assert!(
            take_pair_code(&c, &code, 101).unwrap(),
            "4 wrong tries in all"
        );

        let (code, _) = new_pair_code(&mut c, 100).unwrap();
        for _ in 0..PAIR_TRIES {
            take_pair_code(&c, "WRONG", 101).unwrap();
        }
        assert!(!take_pair_code(&c, &code, 101).unwrap(), "void after 5");
    }
}
