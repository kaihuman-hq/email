//! Markup of the Projects page and its fragments (docs/plans/projects-plan.md, section 5;
//! docs/workflow-api.md, "Projects"). The browser codes against these class / data names.

use maud::{Markup, html};

use super::templates::{avatar, fmt_time, icon, url_escape};
use crate::db::project_timeline::{Entry, sent_count};
use crate::db::projects::{ProjectContact, ProjectSummary};

/// Sent entries shown before "Show all".
pub const TL_SHOWN: usize = 4;

/// `section#projects`: the list of projects, the selected one's head, its mail (loaded from
/// `/view/project`) and its people. `selected` indexes `all`; `people` belong to it.
pub fn page(
    all: &[ProjectSummary],
    selected: Option<usize>,
    people: &[ProjectContact],
    tl: &[Entry],
    now: i64,
) -> Markup {
    let Some(sel) = selected.and_then(|i| all.get(i)) else {
        return html! {
            section #projects.projects.projects-empty data-view="projects" {
                (super::empty::basic(
                    "folder",
                    "No projects yet",
                    "A project is a Gmail label (Projects/Name) that collects conversations from every folder.",
                ))
                button.btn.btn-primary type="button" data-proj-act="new" { "New project" }
            }
        };
    };
    html! {
        section #projects.projects data-view="projects" data-project=(sel.name) {
            aside.proj-side {
                header.proj-side-head {
                    h2 { "Projects" }
                    button type="button" data-proj-act="new" { "New project" }
                }
                ul.proj-list role="listbox" aria-label="Projects" {
                    @for p in all {
                        li.proj role="option" data-project=(p.name) data-threads=(p.threads)
                            data-unread=(p.unread_threads) data-editable=(p.editable)
                            aria-selected=(p.name == sel.name) style={"--h:" (p.hue)} {
                            a href={"#projects?p=" (url_escape(&p.name))}
                                hx-get={"/projects?p=" (url_escape(&p.name))} hx-target="#list" { (p.name) }
                            span.n { (p.threads) }
                        }
                    }
                }
            }
            div.proj-main {
                header.proj-head {
                    h1 data-proj-name { (sel.name) }
                    @let why = (!sel.editable).then_some("Made in Gmail as a nested label; rename or delete it there");
                    button type="button" data-proj-act="rename" disabled[!sel.editable] title=[why] { "Rename" }
                    button.btn-danger type="button" data-proj-act="delete" disabled[!sel.editable] title=[why] { "Delete" }
                    nav.proj-tabs {
                        button type="button" data-proj-tab="mail" aria-pressed="true" { "Mail " (sel.threads) }
                        button type="button" data-proj-tab="people" aria-pressed="false" { "People " (sel.contacts) }
                    }
                }
                (timeline(tl, now))
                div.proj-mail hx-get={"/view/project?p=" (url_escape(&sel.name))} hx-trigger="load" {}
                ul.proj-people hidden aria-label="People in this project" { (people_items(people)) }
            }
        }
    }
}

/// `section.proj-tl`: when mail was sent in the project, newest first; nothing when no mail
/// was sent. The first `TL_SHOWN` sent entries (and the received marks between them) show,
/// the rest folds under "Show all N".
pub fn timeline(tl: &[Entry], now: i64) -> Markup {
    let n = sent_count(tl);
    if n == 0 {
        return html! {};
    }
    let split = tl
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Entry::Sent { .. }))
        .nth(TL_SHOWN - 1)
        .map_or(tl.len(), |(i, _)| i + 1);
    html! {
        section.proj-tl aria-label="Sent in this project" data-sent=(n) {
            h2.proj-tl-head { (icon("send")) "Sent " span.n { (n) } }
            ol.proj-tl-list { @for e in &tl[..split] { (tl_item(e, now)) } }
            @if split < tl.len() {
                details.proj-tl-more {
                    summary { "Show all " (n) }
                    ol.proj-tl-list { @for e in &tl[split..] { (tl_item(e, now)) } }
                }
            }
        }
    }
}

fn tl_item(e: &Entry, now: i64) -> Markup {
    match e {
        Entry::Sent {
            gm_thrid,
            at,
            to,
            more,
            subject,
        } => html! {
            li.tl-sent data-thrid=(gm_thrid) {
                a href={"/threads/" (gm_thrid)} hx-get={"/threads/" (gm_thrid)} hx-target="#pane"
                    title={"Open: " (subject)} {
                    (tl_time(*at, now))
                    span.tl-to { span { (to) } @if *more > 0 { " " span.tl-more { "+" (more) } } }
                    span.tl-subj { (subject) }
                }
            }
        },
        Entry::Received { gm_thrid, at, n } => html! {
            li.tl-recv data-thrid=(gm_thrid) data-n=(n) title={(n) " received, newest " (fmt_time(*at)) " UTC"} {
                (n) " received"
            }
        },
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// UTC day of a timeline entry (`HH:MM` today, `Yesterday`, `Dec 3`, `Mar 2, 2024`); the
/// projects chunk re-renders `time[data-tl]` in local time (`project-core.ts::tlDay`).
pub fn tl_day(ts: i64, now: i64) -> String {
    let (t, n) = (fmt_time(ts), fmt_time(now));
    let (y, m, d) = (
        &t[..4],
        t[5..7].parse::<usize>().unwrap_or(1),
        t[8..10].trim_start_matches('0'),
    );
    match now.div_euclid(86_400) - ts.div_euclid(86_400) {
        ..=0 => t[11..].to_string(),
        1 => "Yesterday".into(),
        _ if &n[..4] == y => format!("{} {d}", MONTHS[(m - 1).min(11)]),
        _ => format!("{} {d}, {y}", MONTHS[(m - 1).min(11)]),
    }
}

fn tl_time(ts: i64, now: i64) -> Markup {
    html! { time datetime={(fmt_time(ts).replacen(' ', "T", 1)) "Z"} data-tl=(ts) title={(fmt_time(ts)) " UTC"} { (tl_day(ts, now)) } }
}

/// The `li.proj-person` items (the body of `ul.proj-people`).
pub fn people_items(people: &[ProjectContact]) -> Markup {
    html! {
        @for c in people {
            li.proj-person data-addr=(c.addr) data-mine=(c.mine) {
                (avatar(if c.name.is_empty() { &c.addr } else { &c.name }, &c.addr))
                b { (if c.name.is_empty() { c.addr.as_str() } else { c.name.as_str() }) }
                " " span.addr { (c.addr) }
                " " span.n title="received / sent" { (c.recv) " / " (c.sent) }
            }
        }
    }
}

/// Picker body of `/threads/{id}/projects`: every project, the thread's ones checked.
pub fn thread_projects(gm_thrid: i64, projects: &[String], available: &[String]) -> Markup {
    html! {
        ul.proj-picker data-thrid=(gm_thrid) role="listbox" aria-label="Projects" {
            @for p in available {
                @let on = projects.contains(p);
                li role="option" data-project=(p) aria-selected=(on) { (p) }
            }
        }
    }
}

/// `.chip-project` of a thread row (hue from the name).
pub fn chip(name: &str) -> Markup {
    html! {
        span.chip.chip-project data-project=(name) style={"--h:" (crate::db::projects::derived_hue(name))} {
            (icon("folder")) (name)
        }
    }
}

/// Thread header chip: a link that opens the project.
pub fn header_chip(name: &str) -> Markup {
    html! {
        a.chip.chip-project href={"#projects?p=" (url_escape(name))} data-project=(name)
            style={"--h:" (crate::db::projects::derived_hue(name))} title="Open project" {
            (icon("folder")) (name)
        }
    }
}

/// "Project" row of the compose form.
pub fn compose_row(projects: &[String], selected: &str) -> Markup {
    html! {
        div.row.cf-project {
            span { "Project" }
            select #compose-project name="project" data-island="project-field" data-create aria-label="Project" {
                option value="" selected[selected.is_empty()] { "No project" }
                @for p in projects {
                    option value=(p) selected[!selected.is_empty() && p == selected] { (p) }
                }
            }
            input type="hidden" name="create_project" value="";
        }
    }
}

/// Text of the `span.chip-kind` of a project row.
pub fn kind_text(kind: &str) -> &'static str {
    match kind {
        "screener" => "Screener",
        "needs-answer" => "Needs answer",
        "waiting" => "Waiting",
        "feed" => "Feed",
        "paper-trail" => "Records",
        "done" => "Done",
        "todo" => "To do",
        "snoozed" => "Snoozed",
        "sent" => "Sent",
        _ => "",
    }
}

/// Chip naming where a conversation of a project lives (project view only).
pub fn kind_chip(kind: &str) -> Markup {
    html! { span.chip.chip-kind data-kind=(kind) { (kind_text(kind)) } }
}

#[cfg(test)]
mod tests {
    use super::tl_day;

    #[test]
    fn tl_day_is_short() {
        let now = 1_765_300_000; // 2025-12-09 17:06 UTC
        assert_eq!(tl_day(now - 3_600, now), "16:06");
        assert_eq!(tl_day(now - 86_400, now), "Yesterday");
        assert_eq!(tl_day(now - 7 * 86_400, now), "Dec 2");
        assert_eq!(tl_day(now - 400 * 86_400, now), "Nov 4, 2024");
    }
}
