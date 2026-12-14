//! Search extras (v21 WP-C, D3): recent searches (`app_kv['recent_q']`) and "Search Gmail
//! instead" (`GET /search?gmail=1&q=`, `ImapCommand::SearchRaw`).

use std::time::Duration;

use axum::Form;
use axum::extract::State;
use axum::http::StatusCode;
use maud::{Markup, html};
use serde::Deserialize;
use tokio::sync::oneshot;

use super::error::AppResult;
use super::routes::{fill_sender_counts, my_addrs, row_meta};
use super::search_templates::{Ctx, Gmail};
use super::{AppState, templates};
use crate::db::push::{kv_get, kv_set};
use crate::db::threads::{self, SearchHit};
use crate::imap::ImapCommand;

const KEY: &str = "recent_q";
const KEEP: usize = 8;
const MAX_LEN: usize = 200;
/// How long a Gmail search may take before the error block shows.
const GMAIL_TIMEOUT: Duration = Duration::from_secs(10);

/// `list` with `q` moved to the front: distinct (case-sensitive), at most [`KEEP`].
/// Empty or over-long input leaves the list as it was.
pub fn push_recent(mut list: Vec<String>, q: &str) -> Vec<String> {
    let q = q.trim();
    if q.is_empty() || q.chars().count() > MAX_LEN {
        return list;
    }
    list.retain(|x| x != q);
    list.insert(0, q.to_string());
    list.truncate(KEEP);
    list
}

fn load(c: &rusqlite::Connection) -> crate::db::DbResult<Vec<String>> {
    Ok(kv_get(c, KEY)?
        .and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok())
        .unwrap_or_default())
}

/// `GET /search/recent`: the list for the empty focused box; an empty body when none.
pub async fn recent(State(s): State<AppState>) -> AppResult<Markup> {
    let list = s.db.call(|c| load(c)).await?;
    Ok(html! {
        @if !list.is_empty() {
            ul.recent-q role="listbox" aria-label="Recent searches" {
                @for q in list.iter().take(KEEP) {
                    li role="option" data-q=(q) { (q) }
                }
            }
        }
    })
}

#[derive(Deserialize)]
pub struct RecentForm {
    #[serde(default)]
    q: String,
}

/// `POST /search/recent`: remember a query that was opened or kept.
pub async fn remember(
    State(s): State<AppState>,
    Form(f): Form<RecentForm>,
) -> AppResult<StatusCode> {
    s.db.call(move |c| {
        let list = push_recent(load(c)?, &f.q);
        kv_set(c, KEY, &serde_json::to_string(&list).unwrap_or_default())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Split Gmail's thread ids (newest first) into the ones stored locally (order kept, no
/// duplicates) and the number that are not.
pub fn split_known(thrids: &[i64], mut known: impl FnMut(i64) -> bool) -> (Vec<i64>, usize) {
    let mut seen = std::collections::HashSet::new();
    let (mut have, mut missing) = (Vec::new(), 0);
    for &t in thrids {
        if !seen.insert(t) {
            continue;
        }
        if known(t) {
            have.push(t);
        } else {
            missing += 1;
        }
    }
    (have, missing)
}

/// The Gmail answer: thread ids, or a reason it failed.
pub(crate) async fn ask(s: &AppState, query: &str) -> Result<Vec<i64>, String> {
    let (ack, rx) = oneshot::channel();
    s.imap_tx
        .try_send(ImapCommand::SearchRaw {
            query: query.to_string(),
            ack,
        })
        .map_err(|_| "the Gmail connection is not available".to_string())?;
    match tokio::time::timeout(GMAIL_TIMEOUT, rx).await {
        Err(_) => Err("no answer within 10 seconds".into()),
        Ok(Err(_)) => Err("the Gmail connection closed".into()),
        Ok(Ok(r)) => r,
    }
}

/// `GET /search?gmail=1&q=`: Gmail's hits as ordinary rows, plus a count of those not stored.
pub async fn gmail(s: &AppState, q: &str) -> AppResult<Markup> {
    let parsed = crate::db::search_query::parse(q);
    let (rows, ctx) = match ask(s, q).await {
        Err(e) => (
            Vec::new(),
            Ctx {
                gmail: Some(Gmail {
                    missing: 0,
                    error: Some(e),
                }),
                ..Ctx::default()
            },
        ),
        Ok(thrids) => {
            let me = my_addrs(s);
            let (rows, missing) =
                s.db.call(move |c| {
                    let mut threads_found = Vec::new();
                    let (have, missing) =
                        split_known(&thrids, |t| match threads::get_thread(c, t) {
                            Ok(Some(row)) => {
                                threads_found.push(row);
                                true
                            }
                            _ => false,
                        });
                    debug_assert_eq!(have.len(), threads_found.len());
                    let mut rows = threads_found
                        .into_iter()
                        .map(|thread| {
                            let m = row_meta(c, &me, thread.gm_thrid)?;
                            let hit = SearchHit {
                                thread,
                                gm_msgid: 0,
                                excerpt: String::new(),
                            };
                            Ok((hit, m))
                        })
                        .collect::<crate::db::DbResult<Vec<_>>>()?;
                    fill_sender_counts(c, &me, &mut rows)?;
                    Ok((rows, missing))
                })
                .await?;
            (
                rows,
                Ctx {
                    gmail: Some(Gmail {
                        missing,
                        error: None,
                    }),
                    ..Ctx::default()
                },
            )
        }
    };
    Ok(templates::search_results_paged(
        q,
        &parsed,
        &rows,
        html! {},
        &ctx,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_dedupes_moves_to_front_and_caps() {
        let mut l = Vec::new();
        for i in 0..10 {
            l = push_recent(l, &format!("q{i}"));
        }
        assert_eq!(l.len(), 8);
        assert_eq!(l[0], "q9");
        l = push_recent(l, "  q5 ");
        assert_eq!(&l[..3], ["q5", "q9", "q8"]);
        assert_eq!(l.iter().filter(|x| *x == "q5").count(), 1);
        assert_eq!(push_recent(l.clone(), "   "), l);
        assert_eq!(push_recent(l.clone(), &"x".repeat(201)), l);
        assert_eq!(push_recent(l.clone(), &"x".repeat(200))[0].len(), 200);
    }

    #[test]
    fn known_and_missing_threads_split() {
        let (have, missing) = split_known(&[5, 4, 5, 9, 3], |t| t != 9 && t != 3);
        assert_eq!(have, vec![5, 4]);
        assert_eq!(missing, 2);
        assert_eq!(split_known(&[], |_| true), (vec![], 0));
    }
}
