//! Sweep (zero plan F1, WP-D): `GET /sweep` page into `#list`, `POST /sweep/act` (JSON answer),
//! `POST /sweep/undo`, `POST /sweep/setup`. Batches come from `zero::sweep::batches`, the same
//! function as `GET /api/v1/sweep`. Markup: `sweep_templates.rs`; browser: `web/src/sweep.ts`.

use axum::Router;
use axum::extract::State;
use axum::routing::get;
use maud::Markup;

use super::AppState;
use super::error::AppResult;
use super::routes::my_addrs;
use super::sweep_templates as tpl;
use crate::db::{DbResult, now_unix, threads};
use crate::zero::sweep::{self, Sample, Sweep};

pub fn router() -> Router<AppState> {
    Router::new().route("/sweep", get(view))
}

/// Rows shown when a batch is opened (Space): at most this many per batch.
const ROWS: usize = 50;

fn rows_of(c: &rusqlite::Connection, sw: &Sweep) -> DbResult<Vec<Vec<Sample>>> {
    let mut out = Vec::with_capacity(sw.batches.len());
    for b in &sw.batches {
        let mut rs = Vec::new();
        for id in b.ids.iter().take(ROWS) {
            let Ok(n) = id.parse::<i64>() else { continue };
            if let Some(t) = threads::get_thread(c, n)? {
                rs.push(Sample {
                    id: id.clone(),
                    subject: t.subject,
                    at: t.last_message_at,
                });
            }
        }
        out.push(rs);
    }
    Ok(out)
}

pub(crate) async fn load(s: &AppState) -> AppResult<(Sweep, Vec<Vec<Sample>>)> {
    let me = my_addrs(s);
    Ok(s.db
        .call(move |c| {
            let sw = sweep::batches(c, now_unix(), &me)?;
            let rows = rows_of(c, &sw)?;
            Ok((sw, rows))
        })
        .await?)
}

async fn view(State(s): State<AppState>) -> AppResult<Markup> {
    let (sw, rows) = load(&s).await?;
    Ok(tpl::page(&sw, &rows, now_unix()))
}
