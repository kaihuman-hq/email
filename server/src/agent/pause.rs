//! Global agent pause (r2 D12): `app_kv['agents_paused']`. While set every agent call answers 503
//! and tokens stay valid.

use rusqlite::Connection;

use crate::db::DbResult;
use crate::db::push::{kv_get, kv_set};

const KEY: &str = "agents_paused";

pub fn is_paused(c: &Connection) -> DbResult<bool> {
    Ok(kv_get(c, KEY)?.is_some_and(|v| v == "1"))
}

/// Pausing also closes every open pairing window.
pub fn set_paused(c: &Connection, on: bool) -> DbResult<()> {
    if on {
        crate::db::agent_auth::close_windows(c)?;
    }
    kv_set(c, KEY, if on { "1" } else { "0" })
}
