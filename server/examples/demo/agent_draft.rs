//! Mock mode only (after `security::seed`, which creates the grant): one agent draft with "send
//! requested" and a recipient the owner never wrote to, for the owner UI (`web/e2e/agent-draft.mjs`).

use email_server::db::{Db, agent_data, now_unix};

pub fn seed(db: &Db) -> anyhow::Result<()> {
    let now = now_unix();
    db.with_conn(|c| {
        let fields = serde_json::json!({
            "to": "Nora Partner <nora@partner-first.example>",
            "cc": "", "bcc": "",
            "subject": "Intro: workshop dates",
            "mode": "", "from": "me@example.com", "thread": "",
        })
        .to_string();
        let body = "Hi Nora,\n\nI would like to propose two dates for the workshop.\n\nSam";
        let key = agent_data::insert(c, "demo0grant00001", body, &fields, now - 300)?;
        agent_data::flag_send(c, "demo0grant00001", &key, now - 120)?;
        Ok(())
    })?;
    Ok(())
}
