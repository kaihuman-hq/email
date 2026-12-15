//! `GET /api/v1/home?tzo=`: Today in one answer (counts, zero streak, screener tiles, agenda,
//! the Today sections with at most four items each).

use axum::Json;
use axum::extract::{Query, State};
use serde::Deserialize;

use super::conv::{self, ApiResult};
use super::model::{AgendaItem, Home, Item, ScreenerBox, Section, Sync as SyncInfo, Tile, Zero};
use crate::calendar::store;
use crate::db::{now_unix, thread_state, threads, today as dbtoday, zero};
use crate::web::AppState;
use crate::web::routes::my_addrs;
use crate::web::today;

#[derive(Deserialize)]
pub struct HomeQuery {
    #[serde(default)]
    tzo: Option<String>,
}

const SECTION_ITEMS: usize = 4;

pub async fn home(State(s): State<AppState>, Query(q): Query<HomeQuery>) -> ApiResult<Json<Home>> {
    let tzo = q
        .tzo
        .as_deref()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(-840, 840);
    let now = now_unix();
    let (from, to) = today::day_bounds(now, tzo);
    let me = my_addrs(&s);
    let mut h =
        s.db.call(move |c| {
            let day = today::load(c, &me, now, tzo)?;
            let counts = conv::counts(c)?;
            let mut sections = Vec::new();
            for sec in &day.secs {
                let key = match sec.key {
                    "needs" => "needs-you",
                    k => k,
                };
                let take: Vec<_> = sec.rows.iter().take(SECTION_ITEMS).cloned().collect();
                let items = conv::items(c, &take, false)?;
                let notes: std::collections::BTreeMap<String, String> = sec
                    .notes
                    .iter()
                    .filter(|(id, _)| take.iter().any(|(t, _)| t.gm_thrid == *id))
                    .map(|(id, n)| (id.to_string(), n.clone()))
                    .collect();
                sections.push(Section {
                    key: key.into(),
                    title: sec.title.into(),
                    total: sec.total as i64,
                    items,
                    notes: (!notes.is_empty()).then_some(notes),
                });
            }
            let problems = day.send_failed + day.sync_problems;
            if problems > 0 {
                sections.push(Section {
                    key: "problems".into(),
                    title: "Problems".into(),
                    total: problems,
                    items: Vec::<Item>::new(),
                    notes: None,
                });
            }
            let handled: i64 = c.query_row(
                "SELECT COALESCE(SUM(n), 0) FROM action_hours WHERE hour >= ?1 AND hour < ?2",
                [from.div_euclid(3600), (to + 3599).div_euclid(3600)],
                |r| r.get(0),
            )?;
            let open = zero::open_count(c)?;
            let st = zero::streak(c, &day.date)?;
            let sync = dbtoday::sync_state(c)?;
            let stored = match sync {
                dbtoday::SyncState::Syncing(n) => n,
                _ => c.query_row("SELECT COALESCE(MAX(id), 0) FROM messages", [], |r| {
                    r.get(0)
                })?,
            };
            let last_at: Option<i64> =
                c.query_row("SELECT MAX(updated_at) FROM sync_state", [], |r| r.get(0))?;
            let senders = threads::list_screener(c, 200)?;
            let n_senders = {
                let mut v: Vec<String> =
                    senders.iter().map(|r| r.from_addr.to_lowercase()).collect();
                v.sort();
                v.dedup();
                v.len() as i64
            };
            let mut tiles: Vec<Tile> = Vec::new();
            let mut seen = std::collections::HashSet::new();
            let counts_by = crate::db::sender_counts::counts(
                c,
                &senders
                    .iter()
                    .map(|r| r.from_addr.as_str())
                    .collect::<Vec<_>>(),
            )?;
            for r in &senders {
                if tiles.len() == 5 {
                    break;
                }
                if seen.insert(r.from_addr.to_lowercase()) {
                    let n = counts_by
                        .get(&r.from_addr.to_lowercase())
                        .copied()
                        .unwrap_or(0);
                    tiles.push(conv::tile(&r.from_name, &r.from_addr, false, n));
                }
            }
            let parked = thread_state::parked_counts(c, now)?;
            Ok(Home {
                open,
                needs_you: threads::needs_action_count(c)?,
                handled_today: handled,
                counts,
                zero: Zero {
                    streak: st.current,
                    best: st.best,
                    done_today: st.zero_today,
                },
                sync: SyncInfo {
                    backfill_done: sync.ready(),
                    stored,
                    last_at: last_at.unwrap_or(0),
                },
                screener: ScreenerBox {
                    senders: n_senders,
                    tiles,
                },
                agenda: Vec::new(),
                sections,
                next_wake: parked.next_wake,
            })
        })
        .await?;
    if let Ok(l) = store::events(&s, from, to, false).await {
        h.agenda = agenda_day(&l.events, from, to, tzo);
    }
    Ok(Json(h))
}

/// The agenda entries of the local day `[from, to)` (cancelled / declined dropped; all-day ones
/// only on their days), all-day first, then by start. Shared with the widget.
pub(super) fn agenda_day(
    events: &[crate::calendar::model::Event],
    from: i64,
    to: i64,
    tzo: i64,
) -> Vec<AgendaItem> {
    let today = crate::calendar::rfc3339_utc(from + 3600 - tzo * 60)[..10].to_string();
    let mut ev: Vec<AgendaItem> = events
        .iter()
        .filter(|e| e.status != "cancelled" && e.my_status != "declined")
        .filter(|e| {
            if e.all_day {
                e.start_date.as_deref().is_some_and(|d| d <= today.as_str())
                    && e.end_date.as_deref().is_none_or(|d| d > today.as_str())
            } else {
                e.start_ts < to && e.end_ts.max(e.start_ts + 1) > from
            }
        })
        .map(|e| AgendaItem {
            start: if e.all_day { from } else { e.start_ts },
            end: if e.all_day { to } else { e.end_ts },
            all_day: e.all_day,
            title: if e.summary.trim().is_empty() {
                "(no title)".into()
            } else {
                e.summary.clone()
            },
            r#where: (!e.location.trim().is_empty()).then(|| e.location.clone()),
        })
        .collect();
    ev.sort_by_key(|e| (!e.all_day, e.start));
    ev
}
