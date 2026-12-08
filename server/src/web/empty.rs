//! Empty states: a calm illustration, the view's copy (`help.rs`), one or two actions with their
//! keys and, loaded on demand (`GET /empty/facts`), what waits elsewhere: counts in the other
//! containers, the next snooze wake-up and the last sync.

use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use maud::{Markup, html};
use serde::Deserialize;

use super::error::AppResult;
use super::templates::{icon, label, time_el};
use super::{AppState, help};
use crate::db::{Container, DbResult, threads, zero};

pub fn router() -> Router<AppState> {
    Router::new().route("/empty/facts", get(facts_route))
}

/// `g` then this key opens the container (`islands/keys.ts`, `GOTO`).
pub fn go_key(c: Container) -> &'static str {
    match c {
        Container::Screener => "g s",
        Container::NeedsAnswer => "g a",
        Container::Waiting => "g w",
        Container::Feed => "g f",
        Container::PaperTrail => "g r",
        Container::Done => "g e",
    }
}

/// `g` then this key opens the calendar (`GOTO`, palette "Go to").
pub const CALENDAR_GO_KEY: &str = "g k";

/// `g` then this key opens `/security` (a full page, so a plain link; palette "Security").
pub const SECURITY_GO_KEY: &str = "g ,";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Go(Container),
    Overview,
    Compose,
    Rules,
}

/// Next steps offered by an empty view (first one is the main button).
fn acts(view: &str) -> &'static [Act] {
    use Container::{Feed, NeedsAnswer, Screener};
    match view {
        "screener" => &[Act::Go(NeedsAnswer), Act::Rules],
        "needs-answer" => &[Act::Compose, Act::Go(Feed)],
        "waiting" => &[Act::Go(NeedsAnswer), Act::Compose],
        "feed" => &[Act::Go(Screener), Act::Rules],
        "paper-trail" => &[Act::Go(Feed), Act::Rules],
        "dev" => &[Act::Go(NeedsAnswer), Act::Rules],
        "needs-you" => &[Act::Go(NeedsAnswer), Act::Overview],
        "search" => &[],
        _ => &[Act::Go(NeedsAnswer)],
    }
}

fn act(a: Act, main: bool) -> Markup {
    let class = if main { "btn" } else { "btn btn-ghost" };
    html! {
        @match a {
            Act::Go(c) => button class=(class) type="button" hx-get={"/containers/" (c.as_str())} hx-target="#list" {
                (icon(c.as_str())) "Go to " (label(c)) kbd { (go_key(c)) }
            },
            Act::Overview => button class=(class) type="button" hx-get="/overview" hx-target="#list" {
                (icon("grid")) "Overview" kbd { "g o" }
            },
            Act::Compose => button class=(class) type="button" hx-get="/compose" hx-target="#pane" {
                (icon("compose")) "Write a message" kbd { "c" }
            },
            Act::Rules => button class=(class) type="button" hx-get="/smart-rules" hx-target="#pane" {
                (icon("rules")) "Rules"
            },
        }
    }
}

/// Icon tile inside two soft rings.
fn art(icon_name: &str) -> Markup {
    html! { div.empty-art aria-hidden="true" { span.empty-icon { (icon(icon_name)) } } }
}

/// Plain empty state (pane pages, tables): illustration and copy.
pub fn basic(icon_name: &str, title: &str, body: &str) -> Markup {
    html! {
        div.empty {
            (art(icon_name))
            p.empty-title { (title) }
            p.muted { (body) }
        }
    }
}

/// Empty list view: copy plus context (`/empty/facts`) and next steps. `view` is a container
/// name, `needs-you`, `dev`, `label`, `search`, `snoozed`, `set-aside` or `todos`.
pub fn view(view: &str, icon_name: &str, title: &str, body: &str) -> Markup {
    let acts = acts(view);
    html! {
        div.empty.empty-rich data-view=(view) {
            (art(icon_name))
            p.empty-title { (title) }
            p.muted { (body) }
            div.empty-facts hx-get={"/empty/facts?view=" (view)} hx-trigger="load, refresh" hx-swap="innerHTML" {}
            @if !acts.is_empty() {
                div.empty-acts { @for (i, a) in acts.iter().enumerate() { (act(*a, i == 0)) } }
            }
        }
    }
}

/// Empty because of the quick filters: offer to clear them.
pub fn filtered(base: &str) -> Markup {
    html! {
        div.empty.empty-rich data-view="filter" {
            (art("search"))
            p.empty-title { "Nothing matches these filters" }
            p.muted { "Turn a filter off or clear them all." }
            div.empty-acts {
                button.btn.btn-primary type="button" hx-get=(base) hx-target="#list" { (icon("x")) "Clear filters" kbd { "f x" } }
            }
        }
    }
}

/// What waits outside the empty view.
#[derive(Debug, Default)]
pub struct Facts {
    pub counts: Vec<(Container, i64)>,
    pub needs: i64,
    pub last_sync: Option<i64>,
    pub next_wake: Option<i64>,
    /// Inbox-zero streak in days (None: game off or no streak).
    pub streak: Option<i64>,
}

pub fn load(c: &rusqlite::Connection) -> DbResult<Facts> {
    Ok(Facts {
        counts: threads::container_counts(c)?,
        needs: c.query_row(
            "SELECT COUNT(*) FROM threads
             WHERE needs_action = 1 AND container != 'done' AND trashed_at IS NULL",
            [],
            |r| r.get(0),
        )?,
        last_sync: c.query_row("SELECT MAX(updated_at) FROM sync_state", [], |r| r.get(0))?,
        next_wake: c.query_row(
            "SELECT MIN(snoozed_until) FROM threads
             WHERE snoozed_until IS NOT NULL AND trashed_at IS NULL",
            [],
            |r| r.get(0),
        )?,
        streak: if zero::enabled(c)? {
            let today = zero::day_str(zero::utc_day(crate::db::now_unix()));
            Some(zero::streak(c, &today)?.current).filter(|n| *n > 0)
        } else {
            None
        },
    })
}

const ELSEWHERE: [Container; 5] = [
    Container::Screener,
    Container::NeedsAnswer,
    Container::Waiting,
    Container::Feed,
    Container::PaperTrail,
];

/// The facts row of an empty view: chips that link to where mail is.
pub fn facts(view: &str, f: &Facts, now: i64) -> Markup {
    let n = |c: Container| {
        f.counts
            .iter()
            .find(|(k, _)| *k == c)
            .map_or(0, |(_, n)| *n)
    };
    let zero = n(Container::Screener) == 0 && n(Container::NeedsAnswer) == 0 && f.needs == 0;
    html! {
        @if zero && view != "search" {
            @if let Some(n) = f.streak {
                button.fact.fact-zero.zero-now type="button" hx-get="/zero" hx-target="#list" title="Inbox-zero streak (g y)" {
                    (icon("check")) "Inbox zero \u{b7} day " (n)
                }
            } @else {
                span.fact.fact-zero { (icon("check")) "Inbox zero" }
            }
        }
        @for c in ELSEWHERE {
            @if c.as_str() != view && n(c) > 0 {
                button.fact type="button" hx-get={"/containers/" (c.as_str())} hx-target="#list"
                    title={"Go to " (label(c)) " (" (go_key(c)) ")"} {
                    (icon(c.as_str())) span { strong { (n(c)) } " in " (label(c)) }
                }
            }
        }
        @if f.needs > 0 && view != "needs-you" {
            button.fact type="button" hx-get="/view/needs-action" hx-target="#list" title={(help::needs_you().tooltip)} {
                (icon("flag")) span { strong { (f.needs) } @if f.needs == 1 { " needs you" } @else { " need you" } }
            }
        }
        @if let Some(w) = f.next_wake.filter(|_| view != "snoozed") {
            button.fact type="button" hx-get="/view/snoozed" hx-target="#list" title="Snoozed conversations" {
                (icon("clock")) span { "Next snooze wakes " (time_el(w, now)) }
            }
        }
        @if let Some(s) = f.last_sync {
            span.fact.fact-sync title="Last sync with Gmail" { "Synced " (time_el(s, now)) }
        }
    }
}

#[derive(Deserialize)]
struct FactsQuery {
    #[serde(default)]
    view: String,
}

/// `GET /empty/facts?view=`: fragment for the facts row of an empty view.
async fn facts_route(State(s): State<AppState>, Query(q): Query<FactsQuery>) -> AppResult<Markup> {
    let f = s.db.call(|c| load(c)).await?;
    Ok(facts(&q.view, &f, crate::db::now_unix()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_offer_actions_with_keys() {
        let h = view("feed", "feed", "Your feed is quiet", "Body").into_string();
        assert!(h.contains(r#"data-view="feed""#) && h.contains("empty-art"));
        assert!(h.contains(r#"hx-get="/containers/screener""#) && h.contains("<kbd>g s</kbd>"));
        assert!(h.contains(r##"hx-get="/smart-rules" hx-target="#pane""##));
        // First action is the main button, the rest are ghosts.
        assert_eq!(h.matches("btn-ghost").count(), 1);
        let h = view("search", "search", "t", "b").into_string();
        assert!(!h.contains("empty-acts"));
        assert!(!basic("rules", "t", "b").into_string().contains("hx-get"));
    }

    #[test]
    fn go_keys_are_unique() {
        let mut keys: Vec<_> = ELSEWHERE.iter().map(|c| go_key(*c)).collect();
        keys.push(go_key(Container::Done));
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 6);
        assert_eq!(CALENDAR_GO_KEY, "g k");
        assert!(!keys.contains(&CALENDAR_GO_KEY));
    }

    #[test]
    fn inbox_zero_needs_all_three_clear() {
        let mut f = Facts::default();
        assert!(facts("done", &f, 0).into_string().contains("Inbox zero"));
        f.needs = 1;
        let h = facts("done", &f, 0).into_string();
        assert!(!h.contains("Inbox zero") && h.contains("<strong>1</strong> needs you"));
        assert!(
            !facts("needs-you", &f, 0)
                .into_string()
                .contains("needs you")
        );
    }
}
