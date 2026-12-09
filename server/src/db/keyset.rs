//! Keyset paging (fix WP-1): a list page continues after the last row the client saw, by its
//! sort key (`last_message_at`, `gm_thrid`), not by a row count. Own removals and new mail
//! therefore never skip or repeat a row. Lists are ordered `last_message_at DESC, gm_thrid DESC`.

use rusqlite::types::Value;

/// Sort key of the last row of a page: `?after=<last_message_at>.<gm_thrid>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub at: i64,
    pub id: i64,
}

impl Cursor {
    /// `"<at>.<id>"`; anything else is `None`.
    pub fn parse(s: &str) -> Option<Self> {
        let (a, b) = s.split_once('.')?;
        Some(Self {
            at: a.parse().ok()?,
            id: b.parse().ok()?,
        })
    }

    pub fn param(&self) -> String {
        format!("{}.{}", self.at, self.id)
    }

    pub fn of(t: &super::threads::ThreadRow) -> Self {
        Self {
            at: t.last_message_at,
            id: t.gm_thrid,
        }
    }
}

/// ` AND (t.last_message_at, t.gm_thrid) < (?n, ?n+1)` for `first` = n, plus its values;
/// empty without a cursor.
pub fn clause(after: Option<Cursor>, first: usize) -> (String, Vec<Value>) {
    match after {
        None => (String::new(), Vec::new()),
        Some(c) => (
            format!(
                " AND (t.last_message_at, t.gm_thrid) < (?{first}, ?{})",
                first + 1
            ),
            vec![c.at.into(), c.id.into()],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_round_trip() {
        let c = Cursor::parse("1700000151.151").unwrap();
        assert_eq!(
            c,
            Cursor {
                at: 1_700_000_151,
                id: 151
            }
        );
        assert_eq!(Cursor::parse(&c.param()), Some(c));
        for bad in ["", "x", "1.", ".2", "1.2.3", "a.b"] {
            assert_eq!(Cursor::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn clause_numbers_params() {
        assert_eq!(clause(None, 3), (String::new(), vec![]));
        let (s, v) = clause(Some(Cursor { at: 5, id: 6 }), 3);
        assert_eq!(s, " AND (t.last_message_at, t.gm_thrid) < (?3, ?4)");
        assert_eq!(v.len(), 2);
    }
}
