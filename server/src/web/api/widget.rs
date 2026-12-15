//! `GET /api/v1/widget?tzo=`: a compact snapshot for iOS widgets (counts, zero streak, the next
//! agenda entries, the newest "needs you" threads).

use axum::Json;
use axum::extract::{Query, State};
use serde::Deserialize;

use super::conv::{self, ApiResult};
use super::home::agenda_day;
use super::model::{Count, Widget, WidgetScreener, WidgetTop, WidgetTotal, Zero};
use crate::calendar::store;
use crate::db::{now_unix, threads, zero};
use crate::web::AppState;
use crate::web::routes::my_addrs;
use crate::web::today;

#[derive(Deserialize)]
pub struct WidgetQuery {
    #[serde(default)]
    tzo: Option<String>,
}

const MAX: usize = 3;

pub async fn widget(
    State(s): State<AppState>,
    Query(q): Query<WidgetQuery>,
) -> ApiResult<Json<Widget>> {
    let tzo = q
        .tzo
        .as_deref()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(-840, 840);
    let now = now_unix();
    let (from, to) = today::day_bounds(now, tzo);
    let me = my_addrs(&s);
    let mut w =
        s.db.call(move |c| {
            let day = today::load(c, &me, now, tzo)?;
            let counts = conv::counts(c)?;
            let total = |k: &str| counts.get(k).map_or(0, |n| n.total);
            let mut seen = std::collections::HashSet::new();
            let mut top = Vec::new();
            for (t, m) in day
                .secs
                .iter()
                .filter(|s| s.key == "needs")
                .flat_map(|s| &s.rows)
            {
                if top.len() == MAX {
                    break;
                }
                // A stack contributes its newest thread (rows come newest first).
                if m.group
                    .as_ref()
                    .is_some_and(|g| !seen.insert(g.key.clone()))
                {
                    continue;
                }
                top.push(WidgetTop {
                    id: t.gm_thrid.to_string(),
                    from: if m.from_name.trim().is_empty() {
                        m.from_addr.clone()
                    } else {
                        m.from_name.clone()
                    },
                    subject: t.subject.clone(),
                    at: t.last_message_at,
                    unread: t.unread_count > 0,
                });
            }
            let st = zero::streak(c, &day.date)?;
            let mut senders: Vec<String> = threads::list_screener(c, 200)?
                .iter()
                .map(|r| r.from_addr.to_lowercase())
                .collect();
            senders.sort();
            senders.dedup();
            Ok(Widget {
                v: 1,
                at: now,
                open: zero::open_count(c)?,
                needs_you: threads::needs_action_count(c)?,
                needs_answer: counts.get("needs-answer").map_or(
                    Count {
                        total: 0,
                        unread: 0,
                    },
                    |n| Count {
                        total: n.total,
                        unread: n.unread,
                    },
                ),
                screener: WidgetScreener {
                    senders: senders.len() as i64,
                },
                waiting: WidgetTotal {
                    total: total("waiting"),
                },
                todos: WidgetTotal {
                    total: total("todos"),
                },
                zero: Zero {
                    streak: st.current,
                    best: st.best,
                    done_today: st.zero_today,
                },
                agenda: Vec::new(),
                top,
            })
        })
        .await?;
    // Today and tomorrow; only what has not ended yet.
    if let Ok(l) = store::events(&s, from, to + 86_400, false).await {
        let mut ev = agenda_day(&l.events, from, to, tzo);
        ev.extend(agenda_day(&l.events, to, to + 86_400, tzo));
        ev.retain(|e| e.end > now);
        ev.truncate(MAX);
        w.agenda = ev;
    }
    Ok(Json(w))
}
