//! Markup of the Projects page and its fragments (docs/plans/projects-plan.md, section 5;
//! docs/workflow-api.md, "Projects"). The browser codes against these class / data names.

use maud::{Markup, html};

use super::templates::{avatar, icon, url_escape};
use crate::db::project_timeline::{Point, counts, encode};
use crate::db::projects::{ProjectContact, ProjectSummary};

/// Sent entries shown before "Show all".

/// `section#projects`: the list of projects, the selected one's head, its mail (loaded from
/// `/view/project`) and its people. `selected` indexes `all`; `people` belong to it.
pub fn page(
    all: &[ProjectSummary],
    selected: Option<usize>,
    people: &[ProjectContact],
    tl: &[Point],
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

/// `section.proj-tl`: the project's activity on one horizontal axis (first mail left, today
/// right). The server sends the points (`project_timeline::encode`) and the counts; the projects
/// chunk draws the circles, clusters, tooltips and zoom (`web/src/project-axis.ts`). Nothing when
/// the project has no mail.
pub fn timeline(pts: &[Point], now: i64) -> Markup {
    if pts.is_empty() {
        return html! {};
    }
    let (sent, recv) = counts(pts);
    let (t0, thr, enc) = encode(pts);
    html! {
        section.proj-tl aria-label="Activity in this project" data-now=(now) data-t0=(t0) data-thr=(thr) data-pts=(enc) {
            div.tl-top {
                h2.proj-tl-head { "Activity" }
                span.tl-sum {
                    span.tl-key.sent aria-hidden="true" {} (sent) " sent"
                    span.tl-key.recv aria-hidden="true" {} (recv) " received"
                }
                nav.tl-zoom aria-label="Timeline zoom" {}
            }
            div.tl-axis role="group" aria-label="Mail over time, oldest left, today right" {}
        }
    }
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
