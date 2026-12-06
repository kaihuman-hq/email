//! Auth storage: sessions, passkeys and the small `auth_kv` store (attempt gates, used
//! challenges, pre-auth tickets, password-failure counter). Storage only: hashing/crypto is the caller's job
//! (`id_hash` is the lowercase hex SHA-256 of the raw session id). Times are unix seconds unless
//! a name says `_ms`.

use rusqlite::{Connection, OptionalExtension, params};

use super::DbResult;

/// Idle timeout: a session unused for this long is gone.
pub const IDLE_SECS: i64 = 7 * 24 * 3600;
/// `last_seen` is rewritten at most once per this many seconds.
pub const TOUCH_SECS: i64 = 60;
/// Most live `chal_used:` rows; past it new marks are refused, never evicted.
pub const MAX_USED_CHALLENGES: i64 = 4096;
/// `auth_kv` gate key for token login (`POST /login`).
pub const TOKEN_GATE: &str = "token_login_at";
/// `auth_kv` gate key for the break-glass enrol form (`POST /auth/enrol`).
pub const ENROL_GATE: &str = "enrol_attempt_at";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub id_hash: String,
    pub created: i64,
    pub last_seen: i64,
    pub expires: i64,
    pub label: String,
    pub stepup_until: i64,
    pub scope: String,
}

const SESSION_COLS: &str = "id_hash, created, last_seen, expires, label, stepup_until, scope";

fn session_from(r: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRow> {
    Ok(SessionRow {
        id_hash: r.get(0)?,
        created: r.get(1)?,
        last_seen: r.get(2)?,
        expires: r.get(3)?,
        label: r.get(4)?,
        stepup_until: r.get(5)?,
        scope: r.get(6)?,
    })
}

/// New session; `last_seen = created`. `scope` is `full` or `enrol`.
pub fn insert_session(
    conn: &Connection,
    id_hash: &str,
    created: i64,
    expires: i64,
    label: &str,
    stepup_until: i64,
    scope: &str,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO sessions (id_hash, created, last_seen, expires, label, stepup_until, scope)
         VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6)",
        params![id_hash, created, expires, label, stepup_until, scope],
    )?;
    Ok(())
}

/// The live session, or `None` when idle- or absolute-expired (such a row is deleted).
pub fn get_session(conn: &Connection, id_hash: &str, now: i64) -> DbResult<Option<SessionRow>> {
    let row = conn
        .query_row(
            &format!("SELECT {SESSION_COLS} FROM sessions WHERE id_hash = ?1"),
            [id_hash],
            session_from,
        )
        .optional()?;
    match row {
        Some(s) if s.expires > now && s.last_seen + IDLE_SECS > now => Ok(Some(s)),
        Some(_) => {
            delete_session(conn, id_hash)?;
            Ok(None)
        }
        None => Ok(None),
    }
}

/// Write `last_seen = now` only when the stored value is at least [`TOUCH_SECS`] old.
/// Returns whether a write happened.
pub fn touch_session(conn: &Connection, id_hash: &str, now: i64) -> DbResult<bool> {
    let n = conn.execute(
        "UPDATE sessions SET last_seen = ?2 WHERE id_hash = ?1 AND last_seen <= ?2 - ?3",
        params![id_hash, now, TOUCH_SECS],
    )?;
    Ok(n > 0)
}

pub fn set_stepup(conn: &Connection, id_hash: &str, until: i64) -> DbResult<bool> {
    let n = conn.execute(
        "UPDATE sessions SET stepup_until = ?2 WHERE id_hash = ?1",
        params![id_hash, until],
    )?;
    Ok(n > 0)
}

pub fn delete_session(conn: &Connection, id_hash: &str) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM sessions WHERE id_hash = ?1", [id_hash])? > 0)
}

/// Delete every session; returns how many.
pub fn delete_all_sessions(conn: &Connection) -> DbResult<usize> {
    Ok(conn.execute("DELETE FROM sessions", [])?)
}

/// Delete sessions past their absolute or idle expiry.
pub fn sweep_sessions(conn: &Connection, now: i64) -> DbResult<usize> {
    Ok(conn.execute(
        "DELETE FROM sessions WHERE expires <= ?1 OR last_seen + ?2 <= ?1",
        params![now, IDLE_SECS],
    )?)
}

/// Live sessions, newest first.
pub fn list_sessions(conn: &Connection, now: i64) -> DbResult<Vec<SessionRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SESSION_COLS} FROM sessions WHERE expires > ?1 AND last_seen + ?2 > ?1
         ORDER BY created DESC, id_hash"
    ))?;
    let rows = stmt.query_map(params![now, IDLE_SECS], session_from)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ---------------------------------------------------------------- passkeys

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyRow {
    pub cred_id: String,
    pub public_key: Vec<u8>,
    pub alg: i64,
    pub sign_count: i64,
    pub name: String,
    pub created: i64,
    pub last_used: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeletePasskey {
    Deleted,
    NotFound,
    /// Refused: it is the only passkey.
    Last,
}

const PK_COLS: &str = "cred_id, public_key, alg, sign_count, name, created, last_used";

fn passkey_from(r: &rusqlite::Row<'_>) -> rusqlite::Result<PasskeyRow> {
    Ok(PasskeyRow {
        cred_id: r.get(0)?,
        public_key: r.get(1)?,
        alg: r.get(2)?,
        sign_count: r.get(3)?,
        name: r.get(4)?,
        created: r.get(5)?,
        last_used: r.get(6)?,
    })
}

/// Errors (constraint) when `cred_id` already exists.
pub fn insert_passkey(
    conn: &Connection,
    cred_id: &str,
    public_key: &[u8],
    alg: i64,
    sign_count: i64,
    name: &str,
    created: i64,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO passkeys (cred_id, public_key, alg, sign_count, name, created)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![cred_id, public_key, alg, sign_count, name, created],
    )?;
    Ok(())
}

pub fn list_passkeys(conn: &Connection) -> DbResult<Vec<PasskeyRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {PK_COLS} FROM passkeys ORDER BY created, cred_id"
    ))?;
    let rows = stmt.query_map([], passkey_from)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get_passkey(conn: &Connection, cred_id: &str) -> DbResult<Option<PasskeyRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {PK_COLS} FROM passkeys WHERE cred_id = ?1"),
            [cred_id],
            passkey_from,
        )
        .optional()?)
}

pub fn passkey_count(conn: &Connection) -> DbResult<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM passkeys", [], |r| r.get(0))?)
}

/// Store the new signature counter and `last_used`; false when the credential is unknown.
pub fn update_passkey_use(
    conn: &Connection,
    cred_id: &str,
    sign_count: i64,
    now: i64,
) -> DbResult<bool> {
    let n = conn.execute(
        "UPDATE passkeys SET sign_count = ?2, last_used = ?3 WHERE cred_id = ?1",
        params![cred_id, sign_count, now],
    )?;
    Ok(n > 0)
}

pub fn rename_passkey(conn: &Connection, cred_id: &str, name: &str) -> DbResult<bool> {
    let n = conn.execute(
        "UPDATE passkeys SET name = ?2 WHERE cred_id = ?1",
        params![cred_id, name],
    )?;
    Ok(n > 0)
}

/// Delete one passkey, never the last one (one atomic statement).
pub fn delete_passkey(conn: &Connection, cred_id: &str) -> DbResult<DeletePasskey> {
    let n = conn.execute(
        "DELETE FROM passkeys WHERE cred_id = ?1 AND (SELECT COUNT(*) FROM passkeys) > 1",
        [cred_id],
    )?;
    if n > 0 {
        return Ok(DeletePasskey::Deleted);
    }
    Ok(if get_passkey(conn, cred_id)?.is_some() {
        DeletePasskey::Last
    } else {
        DeletePasskey::NotFound
    })
}

// ---------------------------------------------------------------- auth_kv

pub fn kv_get(conn: &Connection, key: &str) -> DbResult<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM auth_kv WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}

pub fn kv_set(conn: &Connection, key: &str, value: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO auth_kv (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn kv_delete(conn: &Connection, key: &str) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM auth_kv WHERE key = ?1", [key])? > 0)
}

/// Store `<payload>|<expires>` (for `pre:` keys; read back with [`kv_take`]).
pub fn kv_set_expiring(conn: &Connection, key: &str, payload: &str, expires: i64) -> DbResult<()> {
    kv_set(conn, key, &format!("{payload}|{expires}"))
}

/// Single use: delete the row and return its payload when it had not expired.
/// An expired row is deleted and yields `None`.
pub fn kv_take(conn: &Connection, key: &str, now: i64) -> DbResult<Option<String>> {
    let value: Option<String> = conn
        .query_row(
            "DELETE FROM auth_kv WHERE key = ?1 RETURNING value",
            [key],
            |r| r.get(0),
        )
        .optional()?;
    Ok(value.and_then(|v| {
        let (payload, exp) = v.rsplit_once('|')?;
        (exp.parse::<i64>().ok()? > now).then(|| payload.to_string())
    }))
}

/// Outcome of [`mark_challenge_used`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeMark {
    /// First use: recorded.
    Fresh,
    /// Already used.
    Replay,
    /// [`MAX_USED_CHALLENGES`] live marks exist: refused (only this caller fails).
    Full,
}

/// Record a (MAC-checked) challenge nonce as used until `expires`: key
/// `chal_used:<nonce>`, value `<expires>`. Expired marks are swept first.
pub fn mark_challenge_used(
    conn: &Connection,
    nonce: &str,
    expires: i64,
    now: i64,
) -> DbResult<ChallengeMark> {
    // `chal_used:` .. `chal_used;` is exactly the prefix range (';' follows ':').
    conn.execute(
        "DELETE FROM auth_kv WHERE key >= 'chal_used:' AND key < 'chal_used;'
           AND CAST(value AS INTEGER) <= ?1",
        [now],
    )?;
    let key = format!("chal_used:{nonce}");
    if kv_get(conn, &key)?.is_some() {
        return Ok(ChallengeMark::Replay);
    }
    let live: i64 = conn.query_row(
        "SELECT COUNT(*) FROM auth_kv WHERE key >= 'chal_used:' AND key < 'chal_used;'",
        [],
        |r| r.get(0),
    )?;
    if live >= MAX_USED_CHALLENGES {
        return Ok(ChallengeMark::Full);
    }
    let n = conn.execute(
        "INSERT OR IGNORE INTO auth_kv (key, value) VALUES (?1, ?2)",
        params![key, expires.to_string()],
    )?;
    Ok(if n > 0 {
        ChallengeMark::Fresh
    } else {
        ChallengeMark::Replay
    })
}

/// Attempt gate: at most one attempt per second, globally, per `key` ([`TOKEN_GATE`],
/// [`ENROL_GATE`]). True = attempt allowed (and recorded). Atomic UPDATE (unix ms).
pub fn attempt_gate(conn: &Connection, key: &str, now_ms: i64) -> DbResult<bool> {
    conn.execute(
        "INSERT OR IGNORE INTO auth_kv (key, value) VALUES (?1, '0')",
        [key],
    )?;
    let n = conn.execute(
        "UPDATE auth_kv SET value = ?2
         WHERE key = ?1 AND CAST(value AS INTEGER) <= ?2 - 1000",
        params![key, now_ms],
    )?;
    Ok(n > 0)
}

/// Password failures: `(count, locked_until_unix)`; `(0, 0)` when none.
pub fn pw_fail_get(conn: &Connection) -> DbResult<(u32, i64)> {
    Ok(kv_get(conn, "pw_fail")?
        .and_then(|v| {
            let (c, u) = v.split_once('|')?;
            Some((c.parse().ok()?, u.parse().ok()?))
        })
        .unwrap_or((0, 0)))
}

/// Count one failure. From the 5th on, lock for `min(2^(n-5), 900)` s. Returns the new state.
pub fn pw_fail_record(conn: &Connection, now: i64) -> DbResult<(u32, i64)> {
    let (count, _) = pw_fail_get(conn)?;
    let count = count.saturating_add(1);
    let until = if count >= 5 {
        now + (1i64 << (count - 5).min(10)).min(900)
    } else {
        0
    };
    kv_set(conn, "pw_fail", &format!("{count}|{until}"))?;
    Ok((count, until))
}

pub fn pw_fail_reset(conn: &Connection) -> DbResult<()> {
    kv_delete(conn, "pw_fail")?;
    Ok(())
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
    fn session_expiry_idle_and_absolute() {
        let c = conn();
        insert_session(&c, "a", 1000, 1000 + 30 * 86400, "x", 1600, "full").unwrap();
        let s = get_session(&c, "a", 2000).unwrap().unwrap();
        assert_eq!(
            (s.scope.as_str(), s.stepup_until, s.last_seen),
            ("full", 1600, 1000)
        );
        // idle: last_seen + 7d
        assert!(get_session(&c, "a", 1000 + IDLE_SECS).unwrap().is_none());
        assert!(get_session(&c, "a", 2000).unwrap().is_none(), "deleted");

        insert_session(&c, "b", 0, 5000, "", 0, "enrol").unwrap();
        assert!(get_session(&c, "b", 4999).unwrap().is_some());
        assert!(get_session(&c, "b", 5000).unwrap().is_none());
    }

    #[test]
    fn touch_is_throttled_and_extends_idle() {
        let c = conn();
        insert_session(&c, "a", 1000, 10_000_000, "", 0, "full").unwrap();
        assert!(!touch_session(&c, "a", 1059).unwrap());
        assert!(touch_session(&c, "a", 1060).unwrap());
        assert_eq!(get_session(&c, "a", 1060).unwrap().unwrap().last_seen, 1060);
        assert!(!touch_session(&c, "a", 1100).unwrap());
        assert!(
            get_session(&c, "a", 1060 + IDLE_SECS - 1)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn stepup_delete_list_sweep() {
        let c = conn();
        insert_session(&c, "a", 10, 1_000_000, "", 0, "full").unwrap();
        insert_session(&c, "b", 20, 1_000_000, "", 0, "full").unwrap();
        insert_session(&c, "c", 5, 40, "", 0, "full").unwrap();
        assert!(set_stepup(&c, "a", 700).unwrap());
        assert!(!set_stepup(&c, "zz", 700).unwrap());
        assert_eq!(get_session(&c, "a", 30).unwrap().unwrap().stepup_until, 700);
        let ids: Vec<_> = list_sessions(&c, 50)
            .unwrap()
            .into_iter()
            .map(|s| s.id_hash)
            .collect();
        assert_eq!(ids, ["b", "a"], "expired c hidden, newest first");
        assert_eq!(sweep_sessions(&c, 50).unwrap(), 1);
        assert!(delete_session(&c, "a").unwrap());
        assert!(!delete_session(&c, "a").unwrap());
        assert_eq!(delete_all_sessions(&c).unwrap(), 1);
        assert!(list_sessions(&c, 50).unwrap().is_empty());
    }

    #[test]
    fn passkey_crud_and_last_guard() {
        let c = conn();
        insert_passkey(&c, "k1", &[1, 2, 3], -7, 0, "Phone", 10).unwrap();
        assert!(insert_passkey(&c, "k1", &[9], -7, 0, "dup", 11).is_err());
        insert_passkey(&c, "k2", &[4], -257, 0, "Key", 20).unwrap();
        assert_eq!(passkey_count(&c).unwrap(), 2);
        assert_eq!(list_passkeys(&c).unwrap()[0].cred_id, "k1");

        assert!(update_passkey_use(&c, "k1", 5, 99).unwrap());
        let p = get_passkey(&c, "k1").unwrap().unwrap();
        assert_eq!(
            (p.sign_count, p.last_used, p.public_key),
            (5, Some(99), vec![1, 2, 3])
        );
        assert!(!update_passkey_use(&c, "nope", 1, 1).unwrap());
        assert!(rename_passkey(&c, "k2", "Laptop").unwrap());
        assert_eq!(get_passkey(&c, "k2").unwrap().unwrap().name, "Laptop");

        assert_eq!(delete_passkey(&c, "nope").unwrap(), DeletePasskey::NotFound);
        assert_eq!(delete_passkey(&c, "k1").unwrap(), DeletePasskey::Deleted);
        assert_eq!(delete_passkey(&c, "k2").unwrap(), DeletePasskey::Last);
        assert_eq!(passkey_count(&c).unwrap(), 1);
    }

    #[test]
    fn kv_basic_and_take_single_use() {
        let c = conn();
        assert_eq!(kv_get(&c, "k").unwrap(), None);
        kv_set(&c, "k", "1").unwrap();
        kv_set(&c, "k", "2").unwrap();
        assert_eq!(kv_get(&c, "k").unwrap().as_deref(), Some("2"));
        assert!(kv_delete(&c, "k").unwrap());
        assert!(!kv_delete(&c, "k").unwrap());

        kv_set_expiring(&c, "pre:x", "a|b", 100).unwrap();
        assert_eq!(kv_take(&c, "pre:x", 99).unwrap().as_deref(), Some("a|b"));
        assert_eq!(kv_take(&c, "pre:x", 99).unwrap(), None, "single use");
        kv_set_expiring(&c, "pre:y", "p", 100).unwrap();
        assert_eq!(kv_take(&c, "pre:y", 100).unwrap(), None, "expired");
        assert_eq!(kv_get(&c, "pre:y").unwrap(), None, "and gone");
    }

    #[test]
    fn challenge_marks_single_use_sweep_and_cap() {
        let c = conn();
        assert_eq!(
            mark_challenge_used(&c, "n1", 100, 50).unwrap(),
            ChallengeMark::Fresh
        );
        assert_eq!(
            mark_challenge_used(&c, "n1", 100, 60).unwrap(),
            ChallengeMark::Replay
        );
        // Swept once expired (the challenge itself is refused by then anyway).
        mark_challenge_used(&c, "n2", 500, 100).unwrap();
        assert_eq!(kv_get(&c, "chal_used:n1").unwrap(), None);
        for i in 1..MAX_USED_CHALLENGES {
            mark_challenge_used(&c, &format!("x{i}"), 1000, 200).unwrap();
        }
        assert_eq!(
            mark_challenge_used(&c, "late", 1000, 200).unwrap(),
            ChallengeMark::Full
        );
        assert_eq!(
            mark_challenge_used(&c, "x1", 1000, 200).unwrap(),
            ChallengeMark::Replay,
            "existing marks kept"
        );
        assert_eq!(
            mark_challenge_used(&c, "late", 1000, 500).unwrap(),
            ChallengeMark::Fresh,
            "room again once n2 expired"
        );
        assert!(kv_get(&c, "chal_usedXn").unwrap().is_none());
    }

    #[test]
    fn attempt_gates_one_per_second_each() {
        let c = conn();
        assert!(attempt_gate(&c, TOKEN_GATE, 1_700_000_000_000).unwrap());
        assert!(!attempt_gate(&c, TOKEN_GATE, 1_700_000_000_500).unwrap());
        assert!(
            attempt_gate(&c, ENROL_GATE, 1_700_000_000_500).unwrap(),
            "own gate"
        );
        assert!(!attempt_gate(&c, ENROL_GATE, 1_700_000_000_600).unwrap());
        assert!(!attempt_gate(&c, TOKEN_GATE, 1_700_000_000_999).unwrap());
        assert!(attempt_gate(&c, TOKEN_GATE, 1_700_000_001_000).unwrap());
        assert_eq!(
            kv_get(&c, "token_login_at").unwrap().as_deref(),
            Some("1700000001000")
        );
    }

    #[test]
    fn pw_fail_backoff() {
        let c = conn();
        assert_eq!(pw_fail_get(&c).unwrap(), (0, 0));
        for n in 1..=4 {
            assert_eq!(pw_fail_record(&c, 100).unwrap(), (n, 0));
        }
        assert_eq!(pw_fail_record(&c, 100).unwrap(), (5, 101));
        assert_eq!(pw_fail_record(&c, 100).unwrap(), (6, 102));
        assert_eq!(pw_fail_record(&c, 100).unwrap(), (7, 104));
        for _ in 0..20 {
            pw_fail_record(&c, 100).unwrap();
        }
        assert_eq!(pw_fail_get(&c).unwrap().1, 1000, "capped at 900 s");
        pw_fail_reset(&c).unwrap();
        assert_eq!(pw_fail_get(&c).unwrap(), (0, 0));
    }
}
