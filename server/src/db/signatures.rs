//! Signatures per identity address (markdown, ≤ 2 KiB) with "new mail" / "replies" toggles.
//! An identity without a row falls back to its config `signature` (on for both).

use rusqlite::{Connection, params};
use serde::Serialize;

use super::DbResult;
use crate::config::Identity;

pub const MAX_BODY: usize = 2 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Signature {
    pub address: String,
    pub name: String,
    pub body: String,
    pub on_new: bool,
    pub on_reply: bool,
}

pub fn valid_body(body: &str) -> Result<(), &'static str> {
    if body.len() > MAX_BODY {
        return Err("signature is longer than 2 KiB");
    }
    Ok(())
}

/// Stored rows are keyed by lowercase address.
fn key(address: &str) -> String {
    address.trim().to_ascii_lowercase()
}

/// One entry per identity (config order): saved row, else the config seed, else empty.
pub fn list(conn: &Connection, identities: &[Identity]) -> DbResult<Vec<Signature>> {
    let mut stmt =
        conn.prepare_cached("SELECT body, on_new, on_reply FROM signatures WHERE address = ?1")?;
    let mut out = Vec::new();
    for i in identities {
        let row = stmt
            .query_row([key(&i.email)], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)? != 0,
                    r.get::<_, i64>(2)? != 0,
                ))
            })
            .ok();
        let (body, on_new, on_reply) =
            row.unwrap_or_else(|| (i.signature.clone().unwrap_or_default(), true, true));
        out.push(Signature {
            address: i.email.clone(),
            name: i.name.clone(),
            body,
            on_new,
            on_reply,
        });
    }
    Ok(out)
}

/// Insert or replace (`address` must be a configured identity).
pub fn upsert(
    conn: &Connection,
    address: &str,
    body: &str,
    on_new: bool,
    on_reply: bool,
    now: i64,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO signatures (address, body, on_new, on_reply, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(address) DO UPDATE SET body = excluded.body, on_new = excluded.on_new,
           on_reply = excluded.on_reply, updated_at = excluded.updated_at",
        params![key(address), body, on_new, on_reply, now],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn ident(email: &str, sig: Option<&str>) -> Identity {
        Identity {
            email: email.into(),
            name: "N".into(),
            provider: "p".into(),
            default: false,
            signature: sig.map(Into::into),
        }
    }

    #[test]
    fn config_seed_then_saved_row_wins() {
        let db = Db::open_in_memory().unwrap();
        let ids = [ident("Me@A.com", Some("seed")), ident("b@a.com", None)];
        db.with_conn(|c| {
            let l = list(c, &ids)?;
            assert_eq!(
                (l[0].body.as_str(), l[0].on_new, l[0].on_reply),
                ("seed", true, true)
            );
            assert_eq!(l[1].body, "");
            upsert(c, "me@a.com", "**Me**", false, true, 1)?;
            upsert(c, "ME@a.com", "**Me2**", false, true, 2)?;
            let l = list(c, &ids)?;
            assert_eq!(l[0].body, "**Me2**");
            assert!(!l[0].on_new && l[0].on_reply);
            assert_eq!(l[0].address, "Me@A.com");
            Ok(())
        })
        .unwrap();
        assert!(valid_body(&"x".repeat(MAX_BODY)).is_ok());
        assert!(valid_body(&"x".repeat(MAX_BODY + 1)).is_err());
    }
}
