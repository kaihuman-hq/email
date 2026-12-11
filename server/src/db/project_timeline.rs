//! Activity timeline of a project (`section.proj-tl` above the project's mail): one point per
//! message (time, sent by me or not, thread). The browser draws the horizontal axis, clusters
//! and zoom (`web/src/project-axis-core.ts`); the server only reads and encodes the points.

use rusqlite::Connection;

use super::DbResult;

/// Newest messages read per project; older ones are not on the axis.
pub const READ_MAX: i64 = 1000;

/// One message on the axis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Point {
    pub gm_thrid: i64,
    pub at: i64,
    pub sent: bool,
}

/// The newest [`READ_MAX`] live messages of the project (label), oldest first; `sent` = from one of `me`.
pub fn read(conn: &Connection, label: &str, me: &[String]) -> DbResult<Vec<Point>> {
    let mut st = conn.prepare_cached(
        "SELECT m.gm_thrid, m.received_at, m.from_addr
         FROM thread_labels tl
         JOIN threads t ON t.gm_thrid = tl.gm_thrid
         JOIN messages m ON m.gm_thrid = tl.gm_thrid
         WHERE tl.label = ?1 AND t.trashed_at IS NULL
         ORDER BY m.received_at DESC, m.id DESC LIMIT ?2",
    )?;
    let mine = |a: &str| me.iter().any(|m| m.eq_ignore_ascii_case(a.trim()));
    let rows = st.query_map(rusqlite::params![label, READ_MAX], |r| {
        let from: String = r.get(2)?;
        Ok(Point {
            gm_thrid: r.get(0)?,
            at: r.get(1)?,
            sent: mine(&from),
        })
    })?;
    let mut out = rows.collect::<Result<Vec<_>, _>>()?;
    out.reverse();
    Ok(out)
}

/// Most messages one `.md` export holds.
pub const EXPORT_MAX: i64 = 20_000;

/// Every live message of the project (label), oldest first, for the Markdown export.
pub fn export_rows(
    conn: &Connection,
    label: &str,
) -> DbResult<Vec<crate::export::timeline::Entry>> {
    let mut st = conn.prepare_cached(
        "SELECT m.gm_thrid, m.received_at, m.from_name, m.from_addr, m.subject
         FROM thread_labels tl
         JOIN threads t ON t.gm_thrid = tl.gm_thrid
         JOIN messages m ON m.gm_thrid = tl.gm_thrid
         WHERE tl.label = ?1 AND t.trashed_at IS NULL
         ORDER BY m.received_at ASC, m.id ASC LIMIT ?2",
    )?;
    let rows = st.query_map(rusqlite::params![label, EXPORT_MAX], |r| {
        Ok(crate::export::timeline::Entry {
            gm_thrid: r.get(0)?,
            at: r.get(1)?,
            from_name: r.get(2)?,
            from_addr: r.get(3)?,
            subject: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Compact form for `data-*` attributes (points oldest first):
/// `t0` = first time (unix s), `thr` = distinct thread ids (space separated, first-seen order),
/// `pts` = per point `<seconds since t0, base 36><+ sent | - received><thread index, base 36>`,
/// space separated. About 10 bytes per point.
pub fn encode(pts: &[Point]) -> (i64, String, String) {
    let t0 = pts.first().map_or(0, |p| p.at);
    let mut thr: Vec<i64> = Vec::new();
    let mut out = String::with_capacity(pts.len() * 10);
    for p in pts {
        let i = thr
            .iter()
            .position(|t| *t == p.gm_thrid)
            .unwrap_or_else(|| {
                thr.push(p.gm_thrid);
                thr.len() - 1
            });
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&b36((p.at - t0).max(0) as u64));
        out.push(if p.sent { '+' } else { '-' });
        out.push_str(&b36(i as u64));
    }
    let thr = thr.iter().map(i64::to_string).collect::<Vec<_>>().join(" ");
    (t0, thr, out)
}

fn b36(mut n: u64) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut s = Vec::new();
    loop {
        s.push(D[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// Sent / received counts.
pub fn counts(pts: &[Point]) -> (usize, usize) {
    let s = pts.iter().filter(|p| p.sent).count();
    (s, pts.len() - s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(t: i64, at: i64, sent: bool) -> Point {
        Point {
            gm_thrid: t,
            at,
            sent,
        }
    }

    #[test]
    fn encode_is_relative_base36_with_a_thread_table() {
        let pts = [
            p(77, 1000, false),
            p(99, 1036, true),
            p(77, 1000 + 36 * 36, true),
        ];
        assert_eq!(
            encode(&pts),
            (1000, "77 99".to_string(), "0-0 10+1 100+0".to_string())
        );
        assert_eq!(encode(&[]), (0, String::new(), String::new()));
        assert_eq!(counts(&pts), (2, 1));
    }
}
