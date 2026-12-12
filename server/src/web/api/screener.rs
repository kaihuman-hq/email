//! `GET /api/v1/screener`: unknown senders, one entry per address (newest thread first).

use axum::Json;
use axum::extract::State;

use super::conv::{self, ApiResult};
use super::model::{Sender, SenderList};
use crate::db::{categories, sender_counts, threads};
use crate::web::AppState;
use crate::web::routes::my_addrs;
use crate::web::routes::row_meta;

const MAX_SENDERS: i64 = 300;

pub async fn screener(State(s): State<AppState>) -> ApiResult<Json<SenderList>> {
    let me = my_addrs(&s);
    let senders =
        s.db.call(move |c| {
            let rows = threads::list_screener(c, MAX_SENDERS)?;
            let addrs: Vec<&str> = rows.iter().map(|r| r.from_addr.as_str()).collect();
            let counts = sender_counts::counts(c, &addrs)?;
            let cats = categories::resolve_many(c, &addrs)?;
            let mut out: Vec<Sender> = Vec::new();
            for r in &rows {
                let addr = r.from_addr.to_lowercase();
                if let Some(s) = out.iter_mut().find(|s| s.addr == addr) {
                    s.n += r.messages;
                    s.thread_ids.push(r.thread.gm_thrid.to_string());
                    if s.subjects.len() < 3 {
                        s.subjects.push(r.thread.subject.clone());
                    }
                    continue;
                }
                let n_from = counts.get(&addr).copied().unwrap_or(0);
                let mine = me.iter().any(|m| m.eq_ignore_ascii_case(&addr));
                out.push(Sender {
                    name: conv::who(&r.from_name, &r.from_addr, mine, n_from).name,
                    domain: addr.rsplit('@').next().unwrap_or("").to_string(),
                    category: cats.get(&addr).map(|c| c.category.id().to_string()),
                    warn: row_meta(c, &me, r.thread.gm_thrid)?.warn,
                    tile: conv::tile(&r.from_name, &r.from_addr, mine, n_from),
                    n: r.messages,
                    subjects: vec![r.thread.subject.clone()],
                    thread_ids: vec![r.thread.gm_thrid.to_string()],
                    addr,
                });
            }
            Ok(out)
        })
        .await?;
    Ok(Json(SenderList { senders }))
}
