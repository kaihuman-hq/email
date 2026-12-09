//! `DEMO_EMPTY=1`: no threads at all (empty states). `DEMO_EMPTY=syncing`: the same, plus the
//! `backfill` key of the sync worker at 1,240 stored messages; `DEMO_EMPTY=first`: key at 0 stored
//! (first-run copy, v21 WP-B).

use email_server::db::Db;

pub fn seed(db: &Db) -> anyhow::Result<()> {
    let mode = std::env::var("DEMO_EMPTY").unwrap_or_default();
    if !["1", "syncing", "first"].contains(&mode.as_str()) {
        return Ok(());
    }
    db.with_conn(|c| {
        c.execute("DELETE FROM threads", [])?;
        if mode != "1" {
            let stored = if mode == "syncing" { 1240 } else { 0 };
            c.execute(
                "INSERT OR REPLACE INTO app_kv (key, value) VALUES ('backfill', ?1)",
                [format!("{{\"done\":false,\"stored\":{stored}}}")],
            )?;
        }
        Ok(())
    })?;
    Ok(())
}
