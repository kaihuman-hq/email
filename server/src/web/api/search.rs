//! `GET /api/v1/search?q=&snap=&n=` (or `after=<snap>.<pos>`): ranked search over stored mail.
//! `next` is `<snap>.<pos>`; page size is fixed (40). `gmail=1` (mobile v2) asks Gmail instead
//! (`ImapCommand::SearchRaw`, like the web's "Search Gmail instead"): one page of the stored
//! threads Gmail names, newest first; `notice` counts those not stored here; 503 when Gmail fails.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use super::conv::{self, ApiError, ApiResult};
use super::model::SearchOut;
use crate::db::search_query;
use crate::web::AppState;
use crate::web::routes::{fill_sender_counts, my_addrs, row_meta};

const PAGE: i64 = 40;

#[derive(Deserialize, Default)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    snap: String,
    #[serde(default)]
    n: i64,
    #[serde(default)]
    after: String,
    #[serde(default)]
    gmail: String,
}

fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c => o.push(c),
        }
    }
    o
}

/// Excerpt markers (`\u{1}` / `\u{2}`, written by the search SQL) become `<mark>` after escaping.
fn excerpt_html(raw: &str) -> String {
    escape(raw)
        .replace('\u{1}', "<mark>")
        .replace('\u{2}', "</mark>")
}

pub async fn search(
    State(s): State<AppState>,
    Query(p): Query<SearchQuery>,
) -> ApiResult<Json<SearchOut>> {
    let (snap, pos) = match p.after.rsplit_once('.') {
        Some((k, n)) if !k.is_empty() => (
            k.to_string(),
            n.parse::<i64>()
                .map_err(|_| ApiError::bad("bad_after", "bad after cursor"))?,
        ),
        _ if p.after.is_empty() => (p.snap.clone(), p.n.max(0)),
        _ => return Err(ApiError::bad("bad_after", "bad after cursor")),
    };
    let q = p.q.trim().to_string();
    let parsed = search_query::parse(&q);
    if parsed.is_empty() {
        return Ok(Json(SearchOut {
            items: Vec::new(),
            next: None,
            did_you_mean: None,
            notice: None,
        }));
    }
    if !p.gmail.is_empty() && p.gmail != "0" {
        return gmail(&s, q).await.map(Json);
    }
    let offset = if snap.is_empty() { 0 } else { pos };
    let me = my_addrs(&s);
    let out =
        s.db.call(move |c| {
            let pg = crate::db::search_snap::page(
                c,
                &q,
                &parsed,
                &me,
                crate::db::now_unix(),
                &snap,
                offset,
                PAGE,
            )?;
            if pg.stale {
                return Ok(None);
            }
            let step = if pg.hits.is_empty() { 1 } else { pg.step };
            let mut rows = Vec::new();
            let mut ex = Vec::new();
            for h in pg.hits {
                let m = row_meta(c, &me, h.thread.gm_thrid)?;
                rows.push((h.thread, m));
                ex.push(h.excerpt);
            }
            fill_sender_counts(c, &me, &mut rows)?;
            let mut items = Vec::new();
            for ((t, m), e) in rows.iter().zip(ex) {
                let e = (!e.is_empty()).then(|| excerpt_html(&e));
                items.push(conv::thread(c, t, m, e)?);
            }
            let suggest = if items.is_empty() && offset == 0 {
                let pairs = crate::db::search_suggest::did_you_mean(c, &parsed)?;
                (!pairs.is_empty()).then(|| crate::db::search_suggest::corrected(&q, &pairs))
            } else {
                None
            };
            let notice = if !pg.fixed.is_empty() {
                Some(format!(
                    "Showing results for {}",
                    crate::db::search_suggest::corrected(&q, &pg.fixed)
                ))
            } else if step > 1 {
                Some("Showing looser matches".to_string())
            } else {
                None
            };
            let next = pg.more.then(|| format!("{}.{}", pg.key, offset + PAGE));
            Ok(Some(SearchOut {
                items,
                next,
                did_you_mean: suggest,
                notice,
            }))
        })
        .await?;
    // The tail's snapshot is gone: the app restarts the search from page 1.
    out.map(Json).ok_or_else(|| {
        ApiError(
            StatusCode::CONFLICT,
            "stale",
            "search snapshot expired".into(),
        )
    })
}

/// Gmail's hits (`X-GM-RAW`) that are stored here, as rows; one page, no tail.
async fn gmail(s: &AppState, q: String) -> ApiResult<SearchOut> {
    let thrids = crate::web::search_extra::ask(s, &q)
        .await
        .map_err(|e| ApiError(StatusCode::SERVICE_UNAVAILABLE, "gmail_unavailable", e))?;
    let me = my_addrs(s);
    let out =
        s.db.call(move |c| {
            let mut found = Vec::new();
            let (_, missing) = crate::web::search_extra::split_known(&thrids, |t| {
                match crate::db::threads::get_thread(c, t) {
                    Ok(Some(row)) => {
                        found.push(row);
                        true
                    }
                    _ => false,
                }
            });
            let mut rows = Vec::new();
            for t in found {
                let m = row_meta(c, &me, t.gm_thrid)?;
                rows.push((t, m));
            }
            fill_sender_counts(c, &me, &mut rows)?;
            let mut items = Vec::new();
            for (t, m) in &rows {
                items.push(conv::thread(c, t, m, None)?);
            }
            let notice = (missing > 0).then(|| {
                let verb = if missing == 1 {
                    "result is"
                } else {
                    "results are"
                };
                format!("{missing} {verb} not stored locally")
            });
            Ok(SearchOut {
                items,
                next: None,
                did_you_mean: None,
                notice,
            })
        })
        .await?;
    Ok(out)
}
