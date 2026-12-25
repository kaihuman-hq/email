//! Sweep page markup (zero plan F1, WP-D): `GET /sweep` into `#list`. The view model mirrors the
//! same `zero::sweep::Sweep` as `GET /api/v1/sweep`. Browser: `web/src/sweep.ts`.

use maud::{Markup, html};

use super::templates::{avatar, icon, rel_time};
use crate::zero::sweep::{Act, Action, Batch, Sample, Setup, Source, Sweep};

use crate::zero::sweep::SECONDS_PER_BATCH as SECS_PER_BATCH;

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn estimate(secs: i64) -> String {
    if secs < 60 {
        "under a minute".into()
    } else {
        format!("about {} min", (secs + 30) / 60)
    }
}

/// "6 batches · 41 mails · about 2 min" (twin of `sweep-core.ts::headText`).
pub fn head_text(batches: i64, mails: i64, secs: i64) -> String {
    format!(
        "{} · {} · {}",
        plural(batches, "batch", "batches"),
        plural(mails, "mail", "mails"),
        estimate(secs)
    )
}

fn cont(c: &str) -> &str {
    match c {
        "feed" => "Feed",
        "paper-trail" | "records" => "Records",
        "done" => "Done",
        "needs-answer" => "Needs answer",
        "waiting" => "Waiting",
        other => other,
    }
}

/// JSON name of an action (`done`, `delete_after`, ...).
pub fn action_name(a: Action) -> &'static str {
    match a {
        Action::Done => "done",
        Action::Delete => "delete",
        Action::DeleteAfter => "delete_after",
        Action::Move => "move",
        Action::UnsubDelete => "unsub_delete",
        Action::Snooze => "snooze",
        Action::Keep => "keep",
    }
}

/// Button text of an action (twin of `sweep-core.ts::actionLabel`).
pub fn label(a: &Act) -> String {
    match a.action {
        Action::Done => "Done".into(),
        Action::Delete => "Delete".into(),
        Action::DeleteAfter => format!("Delete after {} days", a.days.unwrap_or(7)),
        Action::Move => format!("Move to {}", cont(a.to.as_deref().unwrap_or("feed"))),
        Action::UnsubDelete => "Unsubscribe + delete".into(),
        Action::Snooze => "Snooze 1 week".into(),
        Action::Keep => "Keep".into(),
    }
}

/// Key shown on an action button (the Sweep keys of `keymap.json`).
fn key_of(a: &Act) -> Option<&'static str> {
    match a.action {
        Action::Done => Some("d"),
        Action::Delete => Some("#"),
        Action::Move => Some("m"),
        Action::UnsubDelete => Some("u"),
        _ => None,
    }
}

fn source_label(s: Source) -> &'static str {
    match s {
        Source::Expired => "Expired",
        Source::Superseded => "Superseded",
        Source::Proposed => "Proposed",
        Source::Notice => "Notices",
        Source::Feed => "Feed",
        Source::Todo => "To do",
        Source::Rest => "Older",
    }
}

fn source_name(s: Source) -> &'static str {
    match s {
        Source::Expired => "expired",
        Source::Superseded => "superseded",
        Source::Proposed => "proposed",
        Source::Notice => "notice",
        Source::Feed => "feed",
        Source::Todo => "todo",
        Source::Rest => "rest",
    }
}

fn sample_list(cls: &str, items: &[Sample], now: i64, links: bool) -> Markup {
    html! {
        ul class=(cls) {
            @for s in items {
                li data-thrid=(s.id) {
                    @if links {
                        a.sb-subj href={"#t-" (s.id)} hx-get={"/threads/" (s.id)} hx-target="#pane" hx-push-url="false" { (s.subject) }
                    } @else {
                        span.sb-subj { (s.subject) }
                    }
                    @if s.at > 0 { time { (rel_time(s.at, now)) } }
                }
            }
        }
    }
}

fn batch(b: &Batch, rows: &[Sample], i: usize, now: i64) -> Markup {
    let ids = b.ids.join(",");
    let suggest = serde_json::to_string(&b.suggest).unwrap_or_default();
    let (aname, aaddr) = b
        .avatar
        .as_ref()
        .map(|a| (a.name.as_str(), a.addr.as_str()))
        .unwrap_or((b.title.as_str(), b.title.as_str()));
    let rows = if rows.is_empty() { &b.sample[..] } else { rows };
    html! {
        li.sweep-batch id={"sb-" (i)} role="option" aria-selected="false" tabindex="-1"
            data-batch=(b.id) data-ids=(ids) data-title=(b.title) data-count=(b.count)
            data-source=(source_name(b.source)) data-suggest=(suggest) {
            (avatar(aname, aaddr))
            div.sb-top {
                h2.sb-title { (b.title) }
                span.sb-n {
                    (plural(b.count, "mail", "mails"))
                    @if b.unread > 0 { " · " (b.unread) " unread" }
                }
                span.sb-src { (source_label(b.source)) }
            }
            @if !b.why.is_empty() { p.sb-why { (b.why) } }
            (sample_list("sb-sample", &b.sample, now, false))
            (sample_list("sb-rows", rows, now, true))
            div.sb-acts {
                button.btn.btn-sm.sb-primary type="button" data-sweep-act="suggest" {
                    (label(&b.suggest)) " " kbd { "Enter" }
                }
                @for a in &b.alts {
                    @if a != &b.suggest && a.action != Action::Keep {
                        button.btn.btn-sm.btn-ghost type="button" data-sweep-act=(action_name(a.action))
                            data-to=[a.to.as_deref()] data-days=[a.days] {
                            (label(a))
                            @if let Some(k) = key_of(a) { " " kbd { (k) } }
                        }
                    }
                }
                button.sb-more type="button" aria-expanded="false" { "Show all " kbd { "Space" } }
                button.btn.btn-sm.btn-ghost.sb-skip type="button" data-sweep-act="keep" {
                    "Skip" " " kbd { "s" }
                }
            }
            @if let Some(r) = &b.rule {
                label.sb-rule title="Save a rule with this action, so this mail sorts itself next time" {
                    input.sb-rule-on type="checkbox" checked data-rule-key=(r.key);
                    span { "+ rule: " (r.text) }
                    kbd { "r" }
                }
            }
        }
    }
}

fn setup_card(s: &Setup) -> Markup {
    html! {
        form.sweep-card.sweep-setup hx-post="/sweep/setup" hx-target="#list" hx-swap="innerHTML" {
            h2 { "Let notices sort themselves" }
            p { "Plain rules you can edit later under Rules. Nothing is deleted without one." }
            @if s.notice_rules {
                fieldset {
                    legend.sr-only { "Notice rules" }
                    label { input type="checkbox" name="notice_rules" value="code" checked; "Login codes " span.muted { "Done, deleted after 1 day" } }
                    label { input type="checkbox" name="notice_rules" value="shipping" checked; "Shipping " span.muted { "Records, newest only, deleted after 30 days" } }
                    label { input type="checkbox" name="notice_rules" value="order" checked; "Orders " span.muted { "Records, newest only, deleted after 30 days" } }
                    label { input type="checkbox" name="notice_rules" value="ci" checked; "CI builds " span.muted { "keep the newest; a failure stays until a pass" } }
                    label { input type="checkbox" name="notice_rules" value="security" checked; "Security notices " span.muted { "Records" } }
                    label { input type="checkbox" name="notice_rules" value="receipt" checked; "Receipts " span.muted { "Records" } }
                    label { input type="checkbox" name="notice_rules" value="account" checked; "Subscriptions and plans " span.muted { "Records" } }
                    label { input type="checkbox" name="notice_rules" value="review" checked; "Rating requests " span.muted { "Done, deleted after 7 days" } }
                }
            }
            @if s.feed_expire {
                fieldset {
                    legend.sr-only { "Feed expiry" }
                    label { input type="checkbox" name="feed_expire_days" value="7" checked; "Feed: unread after 7 days " span.muted { "goes to Done" } }
                    label { input type="checkbox" name="records_expire_days" value="30" checked; "Records: unread after 30 days " span.muted { "goes to Done" } }
                }
            }
            div.sweep-setup-acts {
                button.btn.btn-primary type="submit" { "Turn on" }
                button.btn.btn-ghost type="submit" name="skip" value="1" { "Not now" }
            }
        }
    }
}

fn end_card() -> Markup {
    html! {
        div.sweep-card.sweep-end tabindex="-1" {
            div.sweep-ring { (icon("check")) }
            h2 { "Swept" }
            p { "Nothing left to sort. New mail lands in its lists as usual." }
            div.sweep-end-acts {
                a.btn.btn-ghost href="#overview" hx-get="/overview" hx-target="#list" hx-push-url="false" { "Overview" }
                a.btn.btn-ghost href="#zero" hx-get="/zero" hx-target="#list" hx-push-url="false" { "Zero streak" }
            }
        }
    }
}

/// `rows[i]` = every thread of batch `i` (shown on Space); empty = the sample only.
pub fn page(v: &Sweep, rows: &[Vec<Sample>], now: i64) -> Markup {
    let n = v.batches.len() as i64;
    let mails: i64 = v.batches.iter().map(|b| b.count).sum();
    let est = if v.est_seconds > 0 {
        v.est_seconds
    } else {
        n * SECS_PER_BATCH
    };
    html! {
        section #sweep.sweep data-view="sweep" {
            header.sweep-head {
                h1 { "Sweep" }
                p.sweep-sum aria-live="polite" { (head_text(n, mails, est)) }
                span.sweep-hint { kbd { "Enter" } " suggested · " kbd { "s" } " skip · " kbd { "z" } " undo" }
            }
            @if v.setup.notice_rules || v.setup.feed_expire { (setup_card(&v.setup)) }
            @if v.batches.is_empty() {
                (end_card())
            } @else {
                ol #sweep-batches role="listbox" aria-label="Batches" tabindex="-1" {
                    @for (i, b) in v.batches.iter().enumerate() { (batch(b, rows.get(i).map(|r| &r[..]).unwrap_or(&[]), i, now)) }
                }
            }
            template #sweep-end-tpl { (end_card()) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_text_matches_the_browser_twin() {
        assert_eq!(head_text(6, 41, 90), "6 batches · 41 mails · about 2 min");
        assert_eq!(head_text(1, 1, 15), "1 batch · 1 mail · under a minute");
    }

    #[test]
    fn labels() {
        let mut a = Act::new(Action::Move);
        a.to = Some("feed".into());
        assert_eq!(label(&a), "Move to Feed");
        let mut d = Act::new(Action::DeleteAfter);
        d.days = Some(7);
        assert_eq!(label(&d), "Delete after 7 days");
        assert_eq!(
            label(&Act::new(Action::UnsubDelete)),
            "Unsubscribe + delete"
        );
    }
}
