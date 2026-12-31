//! maud templates: app shell, login, and HTMX fragments.

use maud::{DOCTYPE, Markup, PreEscaped, html};

pub(crate) mod devmail;
mod invite_chip;
pub(crate) mod services;
mod snippet;
pub(crate) mod trackers;
use devmail::{DevInfo, Kind, Status};
pub use invite_chip::{InviteKind, RowInvite};

use super::attachment_templates::attachment_list;
use super::filter_templates::{self, FilterBar};
use super::help;
use crate::config::{Identity, ProviderConfig};
use crate::db::Container;
use crate::db::attachments::AttachmentRow;
use crate::db::categories::SenderCategory;
use crate::db::rules::SenderRule;
use crate::db::threads::{MessageRow, ScreenerRow, SearchHit, ThreadRow};
use crate::db::workflow::LabelSummary;
use crate::workflow::Group;
use crate::workflow::stack_group::{Cand, Slot, group};
use std::collections::{BTreeMap, HashMap};

fn head(title: &str) -> Markup {
    html! {
        meta charset="utf-8";
        meta name="viewport" content="width=device-width, initial-scale=1";
        meta name="color-scheme" content="light dark";
        title { (title) }
        link rel="icon" href="/favicon.svg" type="image/svg+xml";
        link rel="apple-touch-icon" href="/apple-touch-icon.png";
        link rel="manifest" href="/manifest.webmanifest";
        link rel="stylesheet" href=(super::asset_url("assets/app.css"));
    }
}

/// Percent-encode everything but unreserved URL characters.
pub fn url_escape(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

const DEFAULT_LIST: &str = "hx-get=\"/containers/needs-answer\"";

/// Point a shell at another container for its initial list (default view).
pub fn list_shell(index_html: &str, c: Container) -> String {
    index_html.replacen(
        DEFAULT_LIST,
        &format!("hx-get=\"/containers/{}\"", c.as_str()),
        1,
    )
}

/// Point a shell (embedded `index.html` or [`shell`]) at a deep-linked thread:
/// list shows its container, pane loads the thread.
pub fn deep_link_shell(index_html: &str, c: Container, gm_thrid: i64) -> String {
    list_shell(index_html, c).replacen(
        "<main id=\"pane\">",
        &format!("<main id=\"pane\" hx-get=\"/threads/{gm_thrid}\" hx-trigger=\"load\">"),
        1,
    )
}

/// Fallback shell, used when `web/dist/index.html` is not embedded.
pub fn shell() -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head { (head("Mail")) }
            body {
                div #app {
                    aside #sidebar hx-get="/sidebar" hx-trigger="load, mail-changed from:body" hx-swap="morph" hx-disinherit="hx-swap" {}
                    section id="list" class="list-view" aria-label="Conversations" hx-get="/containers/needs-answer" hx-trigger="load" {}
                    main #pane {}
                }
                div #toast-root {}
                div #palette-root {}
                script type="module" src="/assets/app.js" {}
            }
        }
    }
}

pub fn label(c: Container) -> &'static str {
    super::help::name(c)
}

/// Inline stroke icon (24px grid, `currentColor`).
pub fn icon(name: &str) -> Markup {
    let d = match name {
        "screener" => {
            r#"<path d="M12 3l8 3v6c0 4.5-3.4 8.3-8 9-4.6-.7-8-4.5-8-9V6z"/><path d="M9 12l2 2 4-4"/>"#
        }
        "needs-answer" | "reply" => {
            r#"<path d="M9 14L4 9l5-5"/><path d="M4 9h10a6 6 0 0 1 6 6v4"/>"#
        }
        "grid" => {
            r#"<rect x="3.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.5"/>"#
        }
        "pin" => r#"<path d="M9 3h6l-1 6 3 3v2H7v-2l3-3z"/><path d="M12 14v7"/>"#,
        "waiting" | "clock" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#,
        "feed" => {
            r#"<path d="M4 5h13v14H6a2 2 0 0 1-2-2z"/><path d="M17 9h3v8a2 2 0 0 1-2 2"/><path d="M8 9h5M8 13h5"/>"#
        }
        "paper-trail" => r#"<path d="M6 3h12v18l-3-2-3 2-3-2-3 2z"/><path d="M9 8h6M9 12h6"/>"#,
        "done" => r#"<circle cx="12" cy="12" r="9"/><path d="M8 12l3 3 5-6"/>"#,
        "compose" => r#"<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="M14 6l4 4"/>"#,
        "rules" => {
            r#"<path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>"#
        }
        "calendar" => {
            r#"<rect x="4" y="5" width="16" height="15" rx="2"/><path d="M4 10h16M9 3v4M15 3v4"/>"#
        }
        "mail" => {
            r#"<rect x="3.5" y="5.5" width="17" height="13" rx="2"/><path d="M4 7l8 6 8-6"/>"#
        }
        "search" => r#"<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>"#,
        "clip" => {
            r#"<path d="M20 11l-8.5 8.5a5 5 0 0 1-7-7L13 4a3.5 3.5 0 0 1 5 5l-8.5 8.5a2 2 0 0 1-3-3L14 7"/>"#
        }
        "file" => r#"<path d="M7 3h7l5 5v13H7z"/><path d="M14 3v5h5"/>"#,
        "pdf" => {
            r#"<path d="M7 3h7l5 5v13H7z"/><path d="M14 3v5h5"/><path d="M9.5 16.5h5M9.5 13h5"/>"#
        }
        "archive" => {
            r#"<path d="M7 3h7l5 5v13H7z"/><path d="M14 3v5h5"/><path d="M11 11h2M11 14h2M11 17h2"/>"#
        }
        "sheet" => {
            r#"<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M4 10h16M4 15h16M10 4v16"/>"#
        }
        "doc" => {
            r#"<path d="M7 3h7l5 5v13H7z"/><path d="M14 3v5h5"/><path d="M10 12h6M10 15h6M10 18h4"/>"#
        }
        "out" => r#"<path d="M7 17L17 7M9 7h8v8"/>"#,
        "git" => {
            r#"<path d="M6 8.5v7M18 10.5c0 3-3 3.5-6 3.5"/><circle cx="6" cy="6" r="2.5"/><circle cx="6" cy="18" r="2.5"/><circle cx="18" cy="8" r="2.5"/>"#
        }
        "back" => r#"<path d="M15 18l-6-6 6-6"/>"#,
        "moon" => r#"<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"/>"#,
        "image" => {
            r#"<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="9" cy="10" r="2"/><path d="M21 17l-5-5-9 7"/>"#
        }
        "block" => r#"<circle cx="12" cy="12" r="9"/><path d="M6 6l12 12"/>"#,
        "check" => r#"<path d="M5 12l5 5 9-10"/>"#,
        "send" => r#"<path d="M4 12l16-8-6 16-3-7z"/>"#,
        "dots" => {
            r#"<circle cx="5" cy="12" r="1.6"/><circle cx="12" cy="12" r="1.6"/><circle cx="19" cy="12" r="1.6"/>"#
        }
        "command" => {
            r#"<path d="M9 6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3z"/>"#
        }
        "pr" => {
            r#"<circle cx="6" cy="6" r="2.5"/><circle cx="6" cy="18" r="2.5"/><circle cx="18" cy="18" r="2.5"/><path d="M6 8.5v7M18 15.5V10a3 3 0 0 0-3-3h-2"/><path d="M14 4l-3 3 3 3"/>"#
        }
        "issue" => r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="1.5"/>"#,
        "info" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7.5v.5"/>"#,
        "x-circle" => r#"<circle cx="12" cy="12" r="9"/><path d="M9 9l6 6M15 9l-6 6"/>"#,
        "check-circle" => r#"<circle cx="12" cy="12" r="9"/><path d="M8 12l3 3 5-6"/>"#,
        "tag" => r#"<path d="M3 4h8l10 10-8 8L3 12z"/><circle cx="7.5" cy="8.5" r="1.2"/>"#,
        "folder" => {
            r#"<path d="M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>"#
        }
        "shield" => {
            r#"<path d="M12 3l8 3v6c0 4.5-3.4 8.3-8 9-4.6-.7-8-4.5-8-9V6z"/><path d="M12 8v4M12 15v.5"/>"#
        }
        "settings" => {
            r#"<path d="M4 7h10M18 7h2M4 17h2M10 17h10"/><circle cx="16" cy="7" r="2"/><circle cx="8" cy="17" r="2"/>"#
        }
        "lock" => {
            r#"<rect x="4.5" y="10.5" width="15" height="10" rx="2"/><path d="M8 10.5V7.5a4 4 0 0 1 8 0v3"/><path d="M12 14.5v2"/>"#
        }
        "unlock" => {
            r#"<rect x="4.5" y="10.5" width="15" height="10" rx="2"/><path d="M8 10.5V7.5a4 4 0 0 1 7.7-1.5"/><path d="M12 14.5v2"/>"#
        }
        "key" => r#"<circle cx="8" cy="15" r="4"/><path d="M10.8 12.2L20 3M16 7l3 3M14 9l2 2"/>"#,
        "device" => {
            r#"<rect x="3" y="4.5" width="18" height="12" rx="1.5"/><path d="M8.5 20h7M12 16.5V20"/>"#
        }
        "package" => r#"<path d="M12 3l8 4v10l-8 4-8-4V7z"/><path d="M4 7l8 4 8-4M12 11v10"/>"#,
        "crate" => {
            r#"<rect x="3" y="6" width="18" height="14" rx="1.5"/><path d="M3 11h18M9 6v5M15 6v5"/>"#
        }
        "github" => {
            r#"<circle cx="6" cy="5" r="2.5"/><circle cx="6" cy="19" r="2.5"/><circle cx="18" cy="9" r="2.5"/><path d="M6 7.5v9M18 11.5c0 3.5-3 5-9.5 6.5"/>"#
        }
        "chevron" => r#"<path d="M9 6l6 6-6 6"/>"#,
        "eye" => {
            r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#
        }
        "undo" => r#"<path d="M9 14L4 9l5-5"/><path d="M4 9h10a6 6 0 0 1 0 12h-4"/>"#,
        "mail-open" => r#"<path d="M3 10l9-6 9 6v10H3z"/><path d="M3 10l9 6 9-6"/>"#,
        "spam" => r#"<path d="M8 3h8l5 5v8l-5 5H8l-5-5V8z"/><path d="M12 8v5M12 16v.5"/>"#,
        "keyboard" => {
            r#"<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>"#
        }
        "x" => r#"<path d="M6 6l12 12M18 6L6 18"/>"#,
        "home" => {
            r#"<path d="M4 11l8-7 8 7"/><path d="M6 9.5V20h12V9.5"/><path d="M10 20v-5h4v5"/>"#
        }
        "flag" => r#"<path d="M5 21V4M5 4h11l-2 4 2 4H5"/>"#,
        "sweep" => {
            r#"<path d="M14 4l6 6"/><path d="M17 7l-7 7"/><path d="M10 14l-5 1-2 5 5-2 1-5"/><path d="M4 20l3-3"/>"#
        }
        "todo" => {
            r#"<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M8.5 12.5l2.5 2.5 4.5-5"/>"#
        }
        "move" => r#"<path d="M3 7h7l2 2h9v10H3z"/><path d="M10 14h6M13 11l3 3-3 3"/>"#,
        "trash" => r#"<path d="M4 7h16M10 11v6M14 11v6"/><path d="M6 7l1 13h10l1-13M9 7V4h6v3"/>"#,
        "categories" => {
            r#"<rect x="3.5" y="3.5" width="7" height="7" rx="3.5"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="13.5" width="7" height="7" rx="3.5"/>"#
        }
        "cat-finance" => {
            r#"<rect x="3" y="5.5" width="18" height="13" rx="2"/><path d="M3 10h18M7 15h4"/>"#
        }
        "cat-shopping" => r#"<path d="M5 8h14l-1 12H6z"/><path d="M9 8V6a3 3 0 0 1 6 0v2"/>"#,
        "cat-travel" => r#"<path d="M3 13l18-8-5 15-4-6z"/><path d="M12 14l-3 5v-6"/>"#,
        "cat-dev" => r#"<path d="M8 7l-5 5 5 5M16 7l5 5-5 5M13.5 5l-3 14"/>"#,
        "cat-social" => {
            r#"<circle cx="9" cy="8" r="3"/><path d="M3 20a6 6 0 0 1 12 0"/><circle cx="17" cy="9" r="2.5"/><path d="M17 14a5 5 0 0 1 4 6"/>"#
        }
        "cat-news" => {
            r#"<path d="M5 4h12v16H7a2 2 0 0 1-2-2z"/><path d="M17 8h3v10a2 2 0 0 1-2 2"/><path d="M8 8h6M8 12h6M8 16h4"/>"#
        }
        "cat-health" => {
            r#"<path d="M12 20s-8-4.6-8-10.5A4.5 4.5 0 0 1 12 7a4.5 4.5 0 0 1 8 2.5C20 15.4 12 20 12 20z"/>"#
        }
        "cat-civic" => {
            r#"<path d="M3 9l9-5 9 5z"/><path d="M5 9v9M9.5 9v9M14.5 9v9M19 9v9M3 20h18"/>"#
        }
        "cat-personal" => r#"<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>"#,
        "cat-other" => r#"<circle cx="12" cy="12" r="3.5"/>"#,
        _ => "",
    };
    html! { svg.icon viewBox="0 0 24 24" aria-hidden="true" focusable="false" { (PreEscaped(d)) } }
}

/// Sidebar entry: container, unread threads, total threads.
pub struct SidebarCount {
    pub container: Container,
    pub unread: i64,
    pub total: i64,
}

#[allow(clippy::too_many_arguments)]
pub fn sidebar(
    counts: &[SidebarCount],
    active: Option<Container>,
    needs: i64,
    labels: &[LabelSummary],
    // Dev view: (threads, unread or needing you); `None` when `[dev]` is disabled.
    dev: Option<(i64, i64)>,
    // To do: (threads, unread).
    todo: (i64, i64),
    parked: &crate::db::thread_state::Parked,
    // Number of projects (the "Projects" entry).
    projects: usize,
    // Open Sweep batches (`web::sweep_count`).
    sweep: i64,
) -> Markup {
    html! {
        nav.containers aria-label="Containers" {
            @for s in counts {
                @let c = s.container;
                a.container-link href={"#" (c.as_str())} data-container=(c.as_str())
                    aria-current=[(active == Some(c)).then_some("true")]
                    title=(help::container(c).tooltip)
                    hx-get={"/containers/" (c.as_str())} hx-target="#list" hx-push-url="false" {
                    (icon(c.as_str()))
                    span.label { (label(c)) }
                    @if s.unread > 0 {
                        span.count.count-unread aria-label={(s.unread) " unread"} { (s.unread) }
                    } @else if s.total > 0 {
                        span.count aria-label={(s.total) " conversations"} { (s.total) }
                    }
                }
            }
        }
        nav.side-section aria-label="Views" {
            a.container-link href="#home" hx-get="/home" hx-target="#list" hx-push-url="false"
                title="Home: mail per day, yesterday's report, rules at work and arrivals (g b)" {
                (icon("home"))
                span.label { "Home" }
            }
            a.container-link href="#today" hx-get="/today" hx-target="#list" hx-push-url="false"
                title="Today: agenda, what needs you, what is due and what waits for an answer (g h)" {
                (icon("calendar"))
                span.label { "Today" }
            }
            a.container-link.overview-link href="#overview" hx-get="/overview" hx-target="#list"
                hx-push-url="false" title="Overview: Needs answer, Waiting, Feed and Records at once (g o)." {
                (icon("grid"))
                span.label { "Overview" }
            }
            a.container-link href="#calendar" hx-get="/calendar" hx-target="#list"
                hx-push-url="false" title="Calendar (g k)" {
                (icon("calendar"))
                span.label { "Calendar" }
            }
            a.container-link href="#needs-you" hx-get="/view/needs-action" hx-target="#list"
                hx-push-url="false" title=(help::needs_you().tooltip) {
                (icon("flag"))
                span.label { "Needs you" }
                @if needs > 0 { span.count.count-needs aria-label={(needs) " need you"} { (needs) } }
            }
            a.container-link href="#todos" hx-get="/view/todos" hx-target="#list"
                hx-push-url="false" title="To do: your follow-ups, out of the lists (t, g t)." {
                (icon("todo"))
                span.label { "To do" }
                @if todo.1 > 0 { span.count.count-unread aria-label={(todo.1) " unread"} { (todo.1) } }
                @else if todo.0 > 0 { span.count aria-label={(todo.0) " to-dos"} { (todo.0) } }
            }
            a.container-link href="#sweep" hx-get="/sweep" hx-target="#list" hx-push-url="false"
                title="Sweep: open mail in batches, one key each (g q)." {
                (icon("sweep"))
                span.label { "Sweep" }
                @if sweep > 0 { span.count aria-label={(sweep) " batches"} { (sweep) } }
            }
            (parked_group(parked))
            a.container-link href="#categories" hx-get="/categories" hx-target="#list"
                hx-push-url="false" title="Categorize senders (g c)" {
                (icon("categories"))
                span.label { "Categories" }
            }
            @if let Some((total, attention)) = dev {
                a.container-link href="#dev" hx-get="/dev" hx-target="#list" hx-push-url="false" title="Dev (g d)" {
                    (icon("github"))
                    span.label { "Dev" }
                    @if attention > 0 { span.count.count-unread aria-label={(attention) " need attention"} { (attention) } }
                    @else if total > 0 { span.count aria-label={(total) " conversations"} { (total) } }
                }
            }
        }
        nav.side-section.projects-nav aria-label="Projects" {
            a.container-link.projects-link href="#projects" hx-get="/projects" hx-target="#list"
                hx-push-url="false" title="Projects: Gmail labels Projects/Name that gather conversations from every folder (g j)" {
                (icon("folder"))
                span.label { "Projects" }
                @if projects > 0 { span.count aria-label={(projects) " projects"} { (projects) } }
            }
        }
        @if !labels.is_empty() {
            nav.side-section.labels aria-label="Labels" {
                h3.side-h { "Labels" }
                @for l in labels {
                    a.container-link.label-link href="#label"
                        hx-get={"/view/label?label=" (url_escape(&l.name))} hx-target="#list"
                        hx-push-url="false" title=(help::label(&l.name).tooltip) {
                        span.label-dot style={"--h:" (hue(&l.name))} aria-hidden="true" {}
                        span.label { (l.name) }
                        @if l.threads > 0 { span.count { (l.threads) } }
                    }
                }
            }
        }
        div.sidebar-foot {
            button.btn.btn-primary.compose-link type="button" hx-get="/compose" hx-target="#pane" title="Compose (c)" {
                (icon("compose")) span.label { "Compose" } kbd { "c" }
            }
            a.side-link href="#spam" hx-get="/spam" hx-target="#list" hx-push-url="false" title=(help::spam().tooltip) {
                (icon("spam")) span.label { "Spam" }
            }
            a.side-link.rules-link href="#rules" hx-get="/smart-rules" hx-target="#pane" title=(help::rules().tooltip) {
                (icon("rules")) span.label { "Rules" }
            }
            a.side-link.settings-link href="#settings" hx-get="/settings" hx-target="#list" title="Settings: advance, zoom, start view, shortcuts (g p)" {
                (icon("settings")) span.label { "Settings" }
            }
            a.side-link.security-link href="/security" title={"Security: passkeys, password, sessions (" (super::empty::SECURITY_GO_KEY) ")"} {
                (icon("lock")) span.label { "Security" }
            }
            a.side-link.agents-link href="/security/agents" title="Agent access: clients, tokens, log" {
                (icon("shield")) span.label { "Agents" }
            }
            button.side-link type="button" data-theme-toggle title="Toggle light/dark" {
                (icon("moon")) span.label { "Theme" }
            }
            form method="post" action="/logout" {
                button.side-link type="submit" title="Log out" { (icon("out")) span.label { "Log out" } }
            }
        }
    }
}

/// Account block at the sidebar foot (brand desktop chrome): initials, name and address of the
/// default identity. A missing name shows the address part before `@`.
pub fn side_account(name: &str, email: &str) -> Markup {
    let local = email.split('@').next().unwrap_or(email);
    let shown = if name.trim().is_empty() {
        local
    } else {
        name.trim()
    };
    let initials: String = shown
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    html! {
        div.side-account {
            span.acct-av style={"--h:" (hue(email))} aria-hidden="true" { (initials) }
            span.acct-who {
                span.acct-name { (shown) }
                span.acct-addr { (email) }
            }
        }
    }
}

/// Sidebar group under To do: Set aside, Snoozed, Scheduled; "Send failed" and "Sync problems"
/// only when non-zero.
fn parked_group(p: &crate::db::thread_state::Parked) -> Markup {
    let n = |c: i64| html! { @if c > 0 { span.count aria-label={(c) " conversations"} { (c) } } };
    let wake = p.next_wake.map_or_else(
        || "Snoozed: back in your lists later (h).".to_string(),
        |w| format!("Snoozed. Next wake {} UTC.", fmt_time(w)),
    );
    html! {
        div.parked data-parked-group="" role="group" aria-label="Parked" {
            h3.side-h { "Parked" }
            a.container-link href="#set-aside" data-parked="aside" hx-get="/view/set-aside" hx-target="#list"
                hx-push-url="false" title="Set aside: pinned across lists (s)" {
                (icon("pin")) span.label { "Set aside" } (n(p.aside))
            }
            a.container-link href="#snoozed" data-parked="snoozed" hx-get="/view/snoozed" hx-target="#list"
                hx-push-url="false" title=(wake) {
                (icon("clock")) span.label { "Snoozed" } (n(p.snoozed))
            }
            a.container-link href="#scheduled" data-parked="scheduled" hx-get="/outbox/scheduled" hx-target="#pane"
                title="Scheduled sends" {
                (icon("send")) span.label { "Scheduled" } (n(p.scheduled))
            }
            @if p.agent_drafts > 0 {
                a.container-link href="#agent-drafts" data-parked="agent" hx-get="/agent-drafts" hx-target="#pane"
                    title="Drafts written by an agent; nothing is sent until you send it" {
                    (icon("send")) span.label { "Agent drafts" } (n(p.agent_drafts))
                }
            }
            @if p.failed > 0 {
                a.container-link.parked-bad href="#scheduled" data-parked="failed" hx-get="/outbox/scheduled" hx-target="#pane"
                    title="Messages that could not be sent" {
                    (icon("flag")) span.label { "Send failed" } span.count.count-needs { (p.failed) }
                }
            }
            @if p.sync_problems > 0 {
                a.container-link.parked-bad href="#sync-problems" data-parked="sync" hx-get="/sync/problems" hx-target="#pane"
                    title="Changes that did not reach Gmail" {
                    (icon("flag")) span.label { "Sync problems" } span.count.count-needs { (p.sync_problems) }
                }
            }
        }
    }
}

/// `2431` -> `2,431`.
pub(crate) fn group_digits(n: i64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) && c != '-' {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Civil date (UTC) for a day count since the epoch (Howard Hinnant).
pub(crate) fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Unix seconds → `YYYY-MM-DD HH:MM` (UTC).
pub fn fmt_time(ts: i64) -> String {
    let (y, m, d) = civil(ts.div_euclid(86_400));
    let secs = ts.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60
    )
}

/// Unix seconds → ISO 8601 (`YYYY-MM-DDTHH:MMZ`) for `<time datetime>`.
pub(super) fn iso(ts: i64) -> String {
    format!("{}Z", fmt_time(ts).replacen(' ', "T", 1))
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];

/// `2am`, `2:30pm`.
fn clock(secs: i64) -> String {
    let (h, m) = (secs / 3600, secs % 3600 / 60);
    let (h12, half) = ((h + 11) % 12 + 1, if h < 12 { "am" } else { "pm" });
    if m == 0 {
        format!("{h12}{half}")
    } else {
        format!("{h12}:{m:02}{half}")
    }
}

/// List time relative to `now` (UTC; the client re-renders it in local time, the exact
/// time is in `title`): `now`, `10min ago`, `~ 3h ago`, `yesterday 2am`, `Sat 2pm`,
/// `Nov 3` this year, else `Mar 2, 2024`.
pub fn rel_time(ts: i64, now: i64) -> String {
    let (day, today) = (ts.div_euclid(86_400), now.div_euclid(86_400));
    let (y, m, d) = civil(day);
    let at = clock(ts.rem_euclid(86_400));
    let mon = MONTHS[(m - 1).clamp(0, 11) as usize];
    match (now - ts, today - day) {
        (0..60, _) => "now".into(),
        (s @ 60..3600, _) => format!("{}min ago", s / 60),
        (s @ 3600..43_200, _) | (s @ 3600.., 0) => format!("~ {}h ago", (s + 1800) / 3600),
        (_, 0) => at,
        (_, 1) => format!("yesterday {at}"),
        (_, 2..=6) => format!("{} {at}", WEEKDAYS[day.rem_euclid(7) as usize]),
        _ if civil(today).0 == y => format!("{mon} {d}"),
        _ => format!("{mon} {d}, {y}"),
    }
}

pub(super) fn time_el(ts: i64, now: i64) -> Markup {
    html! { time datetime=(iso(ts)) data-ts=(ts) title=(fmt_time(ts)) { (rel_time(ts, now)) } }
}

/// Stable hue for an avatar from an address.
pub(super) fn hue(s: &str) -> u32 {
    s.bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)))
        % 360
}

pub(crate) fn initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

/// Sender avatar: a brand tile for a well-known service, else a tinted initial.
pub(super) fn avatar(name: &str, addr: &str) -> Markup {
    html! {
        @if let Some(s) = services::by_addr(addr) {
            span.avatar.svc data-svc=[(!s.slug.is_empty()).then_some(s.slug)] style={"--svc:" (s.bg) ";--svc-fg:" (s.fg)} title=(s.name) aria-hidden="true" { (s.glyph) }
        } @else {
            span.avatar style={"--h:" (hue(addr))} aria-hidden="true" { (initial(name)) }
        }
    }
}

/// "Double-check" note for a message that claims a known service but points elsewhere.
fn link_warning(m: &MessageRow) -> Markup {
    let w = services::check(
        &m.from_name,
        &m.from_addr,
        m.body_html_clean.as_deref(),
        &m.body_text,
    );
    html! {
        @if let Some(w) = w {
            div.link-warn role="note" {
                (icon("shield"))
                div {
                    p { strong { "Double-check this message. " } (w.reason) }
                    @if !w.hosts.is_empty() {
                        p.link-hosts {
                            span.muted { "Links go to" }
                            @for h in w.hosts.iter().take(6) { code { (h) } }
                            @if w.hosts.len() > 6 { span.muted { "+" (w.hosts.len() - 6) " more" } }
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn display_name<'a>(name: &'a str, addr: &'a str) -> &'a str {
    if name.trim().is_empty() { addr } else { name }
}

/// Per-row extras the list query does not carry.
#[derive(Debug, Clone, Default)]
pub struct RowMeta {
    pub from_name: String,
    pub from_addr: String,
    pub messages: i64,
    pub attachments: bool,
    /// The thread's stack (backend `group_key`), if any.
    pub group: Option<Group>,
    pub needs_action: bool,
    /// User labels, sorted (project labels are in `projects`).
    pub labels: Vec<String>,
    /// Project names of the thread, sorted.
    pub projects: Vec<String>,
    /// Project view only: where the conversation lives (container id, `todo`, `snoozed`,
    /// `sent`), shown as `span.chip-kind` and `li[data-kind]`.
    pub kind: Option<&'static str>,
    /// Emails received from `from_addr` (0 = unknown; shown when above 1).
    pub sender_count: i64,
    /// Link check: why this sender deserves a second look (see [`sender_warning`]).
    pub warn: Option<String>,
    /// Sender category (manual or auto), see `db::categories`.
    pub category: Option<SenderCategory>,
    /// Every message in the thread is from one of my identities (shown as "You").
    pub mine: bool,
    /// The row's sender uses one of my addresses without proof that I sent it (no Gmail
    /// `\Sent`, not in the outbox): shown with its address and a "Claims to be you" chip.
    pub spoofed: bool,
    /// Delete proposal (v16): `(evidence, key)`; the row joins "To be deleted".
    pub proposed: Option<(String, String)>,
    /// Thread id (batch fills key on it).
    pub gm_thrid: i64,
    /// Calendar invite in the newest message (filled in batch by `fill_invites`).
    pub invite: Option<RowInvite>,
}

/// True when the sender's address or display name matches a well-known service.
pub fn looks_like_service(from_name: &str, from_addr: &str) -> bool {
    services::by_addr(from_addr).is_some() || services::claimed(from_name).is_some()
}

/// Link check for a list row: one sentence when the newest message claims a known
/// service but its address or links point elsewhere.
pub fn sender_warning(
    from_name: &str,
    from_addr: &str,
    html: Option<&str>,
    text: &str,
) -> Option<String> {
    services::check(from_name, from_addr, html, text).map(|w| w.reason)
}

fn subject_or_default(subject: &str) -> &str {
    if subject.trim().is_empty() {
        "(no subject)"
    } else {
        subject
    }
}

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Pr => "Pull request",
        Kind::Issue => "Issue",
        Kind::Ci => "CI run",
        Kind::Release => "Release",
        Kind::Security => "Security alert",
        Kind::Package => "Package",
        Kind::Account => "Account",
        Kind::Other => "Notification",
    }
}

fn kind_icon(d: &DevInfo) -> &'static str {
    match d.kind {
        Kind::Pr => "pr",
        Kind::Issue => "issue",
        Kind::Ci if d.status == Status::Failed => "x-circle",
        Kind::Ci => "check-circle",
        Kind::Release => "tag",
        Kind::Security => "shield",
        Kind::Package => "package",
        _ => "feed",
    }
}

fn source_label(s: devmail::Source) -> &'static str {
    match s {
        devmail::Source::GitHub => "GitHub",
        devmail::Source::Npm => "npm",
        devmail::Source::Crates => "crates.io",
    }
}

fn dev_sender(d: &DevInfo) -> String {
    match &d.repo {
        Some(r) => format!("{} · {r}", source_label(d.source)),
        None => source_label(d.source).to_string(),
    }
}

/// Attention chip (when flagged; devmail wording if known) or status chip.
fn dev_chip(d: Option<&DevInfo>, needs: bool) -> Markup {
    html! {
        @if needs {
            span.chip.chip-needs { (d.and_then(|d| d.needs).unwrap_or("Needs you")) }
        } @else if let Some(d) = d {
            @if let Some(l) = d.status_label {
                span class={"chip chip-" (d.status.as_str())} { (l) }
            }
        }
    }
}

fn parse_row(t: &ThreadRow, m: &RowMeta) -> Option<DevInfo> {
    devmail::parse(&m.from_addr, &t.subject, &t.snippet)
}

fn labels_json(labels: &[String]) -> String {
    serde_json::to_string(labels).unwrap_or_else(|_| "[]".into())
}

/// A label chip tinted with the label's sidebar hue.
fn label_chip(l: &str) -> Markup {
    html! { span.chip.chip-label.tinted style={"--h:" (hue(l))} { (l) } }
}

/// Icon-only chip of a row's sender category.
fn category_chip(c: SenderCategory) -> Markup {
    html! {
        span.chip.chip-cat data-cat=(c.category.id()) title={(c.category.label()) " · " (c.source.label())} {
            (icon(c.category.icon())) span.sr-only { (c.category.label()) }
        }
    }
}

/// First two label chips, then `+N`.
fn label_chips(labels: &[String]) -> Markup {
    use crate::workflow::delete_after as da;
    let shown: Vec<&String> = labels
        .iter()
        .filter(|l| !da::is_schedule_label(l))
        .collect();
    html! {
        @for l in shown.iter().take(2) { (label_chip(l)) }
        @if shown.len() > 2 { span.chip.chip-label { "+" (shown.len() - 2) } }
    }
}

/// Earliest valid `Delete/<date>` label of a thread: (`YYYY-MM-DD`, chip text).
fn delete_on(labels: &[String]) -> Option<(String, String)> {
    use crate::workflow::delete_after as da;
    labels
        .iter()
        .filter_map(|l| Some((da::parse(l)?, da::date_of(l)?, da::chip_text(l)?)))
        .min()
        .map(|(_, d, t)| (d, t))
}

fn delete_chip(on: Option<&(String, String)>) -> Markup {
    html! { @if let Some((d, t)) = on { span.chip.chip-delete title={"Deletes on " (d)} { (t) } } }
}

/// DOM id of a thread's list item: refreshes are morphed by id, so a row keeps its node.
fn row_id(t: &ThreadRow) -> String {
    format!("t-{}", t.gm_thrid)
}

/// Count badge on the corner of an avatar (messages in the thread / stack); nothing for one.
fn sender_n(n: i64) -> Markup {
    html! { @if n > 1 { span.av-n title={(n) " messages"} { (n) } } }
}

/// Ring class for sender activity (emails received from the sender): many / mid / few.
/// Empty for unknown (0).
pub(crate) fn activity_class(n: i64) -> &'static str {
    match n {
        20.. => "act-hi",
        5..=19 => "act-mid",
        1..=4 => "act-lo",
        _ => "",
    }
}

fn activity_title(n: i64) -> Option<String> {
    (n > 0).then(|| {
        format!(
            "{n} email{} from this sender",
            if n == 1 { "" } else { "s" }
        )
    })
}

/// Server-rendered hover overlay, only for invite rows with an overlay set. All other rows get
/// their four buttons from the browser (`<template id="row-actions">`, cloned from `data-container`).
fn row_actions(container: &str, invite: &RowInvite) -> Option<Markup> {
    let of = "";
    let done_off = container == "done";
    let tip = |on: bool, text: String, why: &str| {
        if on {
            format!("{text} unavailable: {why}")
        } else {
            text
        }
    };
    // Invite rows: two sets in one overlay (calendar buttons / the mail ones), a toggle each.
    let set = invite_chip::overlay_set(invite)?;
    let i = invite;
    Some(html! {
        span.row-actions data-set=(set) {
            (invite_chip::rsvp_buttons(i))
            span.set-mail {
            button.act type="button" data-act="done" disabled[done_off] title=(tip(done_off, format!("Done{of} (e)"), "already done")) aria-label={"Mark" (of) " done"} { (icon("done")) span.act-l { "Done" } }
            button.act type="button" data-act="trash" title={"Delete" (of) " (#)"} aria-label={"Delete" (of)} { (icon("trash")) span.act-l { "Delete" } }
            button.act type="button" data-act="move" title={"Move" (of) " (m)"} aria-label={"Move" (of) " to…"} { (icon("move")) span.act-l { "Move" } }
            button.act type="button" data-act="menu" title="More actions" aria-label="More actions" aria-haspopup="menu" { (icon("dots")) span.act-l { "More" } }
            (invite_chip::calendar_toggle(i))
            }
        }
    })
}

/// Warning chip for mail that uses one of my addresses but was not sent by me (X7).
fn claims_me_chip() -> Markup {
    html! {
        span.chip.chip-warn title="Uses your address, but you did not send it (no Gmail Sent label, not in the outbox)" {
            (icon("shield")) "Claims to be you"
        }
    }
}

/// Avatar for mail from my own identities: an accent ring around a send mark.
fn avatar_me() -> Markup {
    html! { span.avatar.me title="Sent by you" aria-hidden="true" { (icon("send")) } }
}

/// One thread row. `actions` adds the pick box and hover actions (not in the Screener).
fn thread_row(
    t: &ThreadRow,
    m: &RowMeta,
    excerpt: Option<&str>,
    now: i64,
    actions: bool,
) -> Markup {
    // A forged own address shows the real address, never a display name of its choosing.
    let who = if m.spoofed {
        m.from_addr.as_str()
    } else {
        display_name(&m.from_name, &m.from_addr)
    };
    let dev = parse_row(t, m);
    let unread = t.unread_count > 0;
    let needs = m.needs_action;
    let del = delete_on(&m.labels);
    let subject = match &dev {
        Some(d) if !d.title.is_empty() => d.title.as_str(),
        _ => subject_or_default(&t.subject),
    };
    html! {
        div class={"thread-row" @if unread { " unread" } @if needs { " needs" } @if dev.is_some() { " dev" } @if m.mine { " mine" }}
            data-thrid=(t.gm_thrid) data-container=(t.container) data-status=[dev.as_ref().map(|d| d.status.as_str())]
            data-needs=[needs.then_some("1")] data-labels=(labels_json(&m.labels))
            data-delete-on=[del.as_ref().map(|d| d.0.as_str())]
            data-projects=[(!m.projects.is_empty()).then(|| labels_json(&m.projects))]
            data-from=(m.from_addr.to_lowercase()) data-proposed=[m.proposed.as_ref().map(|p| p.1.as_str())] {
            span class={"lead" @if dev.is_none() && !m.mine { " " (activity_class(m.sender_count)) }}
                title=[(dev.is_none() && !m.mine).then(|| activity_title(m.sender_count)).flatten()] {
                @if let Some(d) = &dev {
                    span class={"ev ev-" (d.status.as_str())} title={(kind_label(d.kind)) " · " (d.status.as_str())} {
                        (icon(kind_icon(d)))
                    }
                } @else if m.mine {
                    (avatar_me())
                } @else {
                    (avatar(who, &m.from_addr))
                }
                @if dev.is_none() { (sender_n(m.messages)) }
                @if actions { span.pick-box aria-hidden="true" {} }
            }
            span.sender { @if let Some(d) = &dev { (dev_sender(d)) } @else if m.mine { span.sender-me { "You" } } @else { (who) } }
            a.line href={"/threads/" (t.gm_thrid)} tabindex="-1" {
                span.subject {
                    @if let Some(r) = dev.as_ref().and_then(|d| d.reference.as_deref()) { span.ref { (r) } " " }
                    @if unread { span.sr-only { "Unread: " } }
                    (subject)
                }
                span.snippet { @if let Some(e) = excerpt { (e) } @else { (snippet::clean(&t.snippet)) } }
            }
            span.meta {
                @if let Some(k) = m.kind { (super::project_templates::kind_chip(k)) }
                @if let Some(i) = &m.invite { (invite_chip::chip(i)) }
                @if let Some((why, _)) = &m.proposed {
                    span.chip.chip-proposed title="Why this is proposed for deletion" { (why) }
                    button.keep type="button" data-act="keep" title="Keep: never propose this mail again (y)" { "Keep" }
                }
                @if m.spoofed { (claims_me_chip()) }
                @if let Some(w) = &m.warn {
                    span.chip.chip-warn title=(w) { (icon("shield")) "Double-check" }
                }
                (dev_chip(dev.as_ref(), needs))
                @if let Some(c) = m.category { (category_chip(c)) }
                @for p in &m.projects { (super::project_templates::chip(p)) }
                (delete_chip(del.as_ref()))
                (label_chips(&m.labels))
                @if m.messages > 1 { span.msg-count title="Messages in thread" { (m.messages) } }
                @if m.attachments { span.clip title="Has attachments" { (icon("clip")) } }
            }
            (time_el(t.last_message_at, now))
            @if let (true, Some(i)) = (actions, m.invite.as_ref()) {
                @if let Some(o) = row_actions(&t.container, i) { (o) }
            }
        }
    }
}

/// Stack icon by group kind.
fn src_icon(kind: &str) -> &'static str {
    match kind {
        "github" => "github",
        "npm" => "package",
        "crates" => "crate",
        "bulk" => "feed",
        _ => "tag",
    }
}

/// Head label by kind. Backend titles for npm / crates already read `npm · pkg`.
fn stack_label(g: &Group) -> Markup {
    let strip = |prefix: &str| {
        g.title
            .strip_prefix(prefix)
            .map(|r| r.trim_start_matches([' ', '·']).trim())
            .unwrap_or(g.title.as_str())
            .to_string()
    };
    html! {
        @match g.kind.as_str() {
            "github" => { "GitHub " span.sep { "·" } " " (g.title) }
            "npm" if g.key == "npm" => { "npm" }
            "npm" => { "npm " span.sep { "·" } " " (strip("npm")) }
            "crates" if g.key == "crates" => { "crates.io" }
            "crates" => { "crates.io " span.sep { "·" } " " (strip("crates.io")) }
            _ => { (g.title) }
        }
    }
}

fn stack_item(
    g: &Group,
    members: &[usize],
    rows: &[(ThreadRow, RowMeta)],
    devs: &[Option<DevInfo>],
    container: &str,
    now: i64,
    listbox: bool,
) -> Markup {
    let n_needs = members.iter().filter(|&&i| rows[i].1.needs_action).count();
    let n_unread = members
        .iter()
        .filter(|&&i| rows[i].0.unread_count > 0)
        .count();
    let mut newest: Vec<usize> = members.to_vec();
    newest.sort_by_key(|&j| (std::cmp::Reverse(rows[j].0.last_message_at), j));
    let title_of = |i: usize| -> String {
        match &devs[i] {
            Some(d) if !d.title.is_empty() => d.title.clone(),
            _ => subject_or_default(&rows[i].0.subject).to_string(),
        }
    };
    let snippet = newest
        .iter()
        .take(3)
        .map(|&i| title_of(i))
        .collect::<Vec<_>>()
        .join(" · ");
    let ts = rows[newest[0]].0.last_message_at;
    html! {
        li.stack id={"s-" (g.key)} data-stack=(g.key) data-source=(g.kind) data-container=(container) role=[listbox.then_some("none")] {
            div class={"thread-row stack-head" @if n_unread > 0 { " unread" } @if n_needs > 0 { " needs" }}
                role=(if listbox { "option" } else { "button" }) tabindex="-1"
                aria-expanded=[(!listbox).then_some("false")] aria-selected=[listbox.then_some("false")]
                id=[listbox.then(|| format!("o-{}", g.key))] data-expanded="false" {
                span.lead {
                    span.src { (icon(src_icon(&g.kind))) }
                    (sender_n(members.iter().map(|&i| rows[i].1.messages).sum()))
                    span.pick-box aria-hidden="true" {}
                }
                span.sender {
                    span.sender-name { (stack_label(g)) }
                    span.stack-n title="Conversations in stack" { (members.len()) }
                }
                span.line {
                    span.snippet { (snippet) }
                }
                span.meta {
                    @if n_needs > 0 { span.chip.chip-needs { (n_needs) " need you" } }
                    @if n_unread > 0 { span.chip.chip-new { (n_unread) " new" } }
                }
                (time_el(ts, now))
            }
            ul.stack-items role=[listbox.then_some("group")] {
                @for &i in members {
                    li id=(row_id(&rows[i].0)) class=[rows[i].1.needs_action.then_some("needs")]
                        role=[listbox.then_some("option")] aria-selected=[listbox.then_some("false")] { (thread_row(&rows[i].0, &rows[i].1, None, now, true)) }
                }
            }
        }
    }
}

fn list_head(title: &str, sub: &str, n: i64) -> Markup {
    html! {
        header.list-head {
            div {
                h1 { (title) @if n > 0 { " " span.list-n { (n) } } }
                p.muted { (sub) }
            }
        }
    }
}

/// [`list_head`] with the quick-filter count ("12 of 240") and chip row.
/// With `loaded`: only that many of the list are on the page so far ("100 of 2,431").
fn list_head_filtered_of(title: &str, sub: &str, bar: &FilterBar, loaded: Option<i64>) -> Markup {
    html! {
        header.list-head {
            div {
                h1 {
                    (title)
                    @if let Some(n) = loaded {
                        " " span.list-n title="Loaded of all in this view" { (n.min(bar.shown)) " of " (group_digits(bar.shown)) }
                    } @else { (filter_templates::count(bar)) }
                }
                p.muted { (sub) }
            }
        }
        (filter_templates::chips(bar))
    }
}

pub(super) fn empty_state(icon_name: &str, title: &str, body: &str) -> Markup {
    super::empty::basic(icon_name, title, body)
}

const ALLOW_TARGETS: [Container; 3] = [
    Container::NeedsAnswer,
    Container::Feed,
    Container::PaperTrail,
];

fn target_select(suggest_feed: bool) -> Markup {
    target_select_pick(if suggest_feed {
        Container::Feed
    } else {
        Container::NeedsAnswer
    })
}

/// Zero plan F5: the select starts at the suggested destination, so `y` / Allow takes it.
fn target_select_pick(pick: Container) -> Markup {
    html! {
        select name="target" aria-label="Allow into" {
            @for c in ALLOW_TARGETS {
                option value=(c.as_str()) selected[c == pick] { (label(c)) }
            }
            @if pick == Container::Done {
                option value="done" selected { (label(Container::Done)) }
            }
        }
    }
}

fn scope_select() -> Markup {
    html! {
        select name="scope" aria-label="Rule scope" {
            option value="sender" { "this sender" }
            option value="domain" { "whole domain" }
        }
    }
}

fn decide_buttons() -> Markup {
    html! {
        button.btn.btn-primary name="action" value="allow" { (icon("check")) "Allow" }
        button.btn.btn-ghost.btn-danger name="action" value="block" { (icon("block")) "Block" }
    }
}

/// Hint line of a suggested Screener destination (zero plan F5).
fn dest_hint(c: Container) -> &'static str {
    match c {
        Container::PaperTrail => "Looks like a notice (receipt, order, shipping): suggest Records",
        Container::Done => "Looks like a login code: suggest Done",
        Container::Feed => "Looks like a newsletter: suggest Feed",
        _ => "",
    }
}

fn screener_row(r: &ScreenerRow, now: i64, dest: Option<Container>) -> Markup {
    let t = &r.thread;
    let who = display_name(&r.from_name, &r.from_addr);
    let meta = RowMeta {
        from_name: r.from_name.clone(),
        from_addr: r.from_addr.clone(),
        sender_count: r.sender_count,
        messages: r.messages,
        // No body here: the name/address mismatch is the part that matters for new senders.
        warn: sender_warning(&r.from_name, &r.from_addr, None, &t.snippet),
        ..RowMeta::default()
    };
    html! {
        li.screener-row id=(row_id(t)) {
            div.screener-who {
                input.pick type="checkbox" name="gm_thrid" value=(t.gm_thrid) form="screener-bulk"
                    aria-label={"Select " (who) " for bulk decision"};
                span class={"av-wrap " (activity_class(r.sender_count))} title=[activity_title(r.sender_count)] { (avatar(who, &r.from_addr)) (sender_n(r.messages)) }
                div.who {
                    strong { (who) }
                    span.addr { (r.from_addr) }
                }
                @if let Some(d) = dest {
                    span.hint data-suggest-dest=(d.as_str()) title="Suggested from the sender and the kind of mail" { (dest_hint(d)) }
                } @else if t.suggest_feed {
                    span.hint title="Has a List-Unsubscribe header" { "Looks like a newsletter: suggest Feed" }
                }
            }
            (thread_row(t, &meta, None, now, false))
            form.decide hx-post="/screener/decide" hx-swap="none" {
                input type="hidden" name="gm_thrid" value=(t.gm_thrid);
                span.decide-label { "Allow into" }
                (match dest {
                    Some(d) => target_select_pick(d),
                    None => target_select(t.suggest_feed),
                })
                (scope_select())
                (decide_buttons())
            }
        }
    }
}

/// Screener: per-sender decisions plus a bulk form over checked rows.
pub fn screener_list(rows: &[ScreenerRow], total: i64) -> Markup {
    screener_list_with(rows, total, &std::collections::HashMap::new())
}

/// [`screener_list`] with suggested destinations per thread (zero plan F5).
pub fn screener_list_with(
    rows: &[ScreenerRow],
    total: i64,
    dest: &std::collections::HashMap<i64, Container>,
) -> Markup {
    let now = crate::db::now_unix();
    html! {
        @let h = help::container(Container::Screener);
        (list_head(label(Container::Screener), &h.subtitle, total))
        @if rows.is_empty() {
            (super::empty::view("screener", "screener", &h.empty.0, &h.empty.1))
        } @else {
            form #screener-bulk.decide.bulk hx-post="/screener/decide" hx-swap="none" {
                span.decide-label { "Selected (x):" }
                (target_select(false))
                (scope_select())
                (decide_buttons())
            }
        }
        ul #threads.threads.screener tabindex="-1" data-container="screener" {
            @for r in rows { (screener_row(r, now, dest.get(&r.thread.gm_thrid).copied())) }
        }
    }
}

pub(super) fn list_items(
    rows: &[(ThreadRow, RowMeta)],
    container: &str,
    stacked: bool,
    now: i64,
) -> Markup {
    list_items_in(rows, container, stacked, now, false)
}

/// [`list_items`]; `listbox`: the rows are options of a `ul#threads[role=listbox]` (v20 A1).
pub(super) fn list_items_in(
    rows: &[(ThreadRow, RowMeta)],
    container: &str,
    stacked: bool,
    now: i64,
    listbox: bool,
) -> Markup {
    list_items_folded(rows, container, stacked, now, listbox, usize::MAX)
}

/// Items a list draws at once (more than fit at 1440 x 900); the rest wait in
/// `<template data-later>` until the list is on screen (`web/src/later.ts`).
pub(super) const LIST_FOLD: usize = 20;

/// [`list_items_in`] with the items from `fold` on inside `<template data-later>`: parsed with
/// the page but given no style, layout or script until the first paint is done.
pub(super) fn list_items_folded(
    rows: &[(ThreadRow, RowMeta)],
    container: &str,
    stacked: bool,
    now: i64,
    listbox: bool,
    fold: usize,
) -> Markup {
    let devs: Vec<Option<DevInfo>> = rows.iter().map(|(t, m)| parse_row(t, m)).collect();
    let cands: Vec<Cand> = rows
        .iter()
        .map(|(t, m)| Cand {
            key: if stacked {
                m.group.as_ref().map(|g| g.key.clone())
            } else {
                None
            },
            needs: m.needs_action,
            ts: t.last_message_at,
        })
        .collect();
    let slots: Vec<(usize, Slot)> = group(&cands).into_iter().enumerate().collect();
    let cut = fold.min(slots.len());
    let item = |n: usize, slot: &Slot| -> Markup {
        html! {
            @match slot {
                Slot::One(i) => {
                    @let i = *i;
                    @if listbox {
                        li role="option" id=(row_id(&rows[i].0)) aria-selected=(n == 0) data-kind=[rows[i].1.kind] { (thread_row(&rows[i].0, &rows[i].1, None, now, true)) }
                    } @else {
                        li id=(row_id(&rows[i].0)) data-kind=[rows[i].1.kind] { (thread_row(&rows[i].0, &rows[i].1, None, now, true)) }
                    }
                }
                Slot::Stack(_, ms) => {
                    @if let Some(g) = rows[ms[0]].1.group.as_ref() {
                        (stack_item(g, ms, rows, &devs, container, now, listbox))
                    }
                }
            }
        }
    };
    html! {
        @for (n, slot) in &slots[..cut] { (item(*n, slot)) }
        @if cut < slots.len() {
            template data-later { @for (n, slot) in &slots[cut..] { (item(*n, slot)) } }
        }
    }
}

/// Keeps the rows of the first `n` top-level items (single rows or whole stacks), in list order:
/// the overview cap counts a stack once, like the item it is in a container list.
pub(super) fn take_items(rows: Vec<(ThreadRow, RowMeta)>, n: usize) -> Vec<(ThreadRow, RowMeta)> {
    let cands: Vec<Cand> = rows
        .iter()
        .map(|(t, m)| Cand {
            key: m.group.as_ref().map(|g| g.key.clone()),
            needs: m.needs_action,
            ts: t.last_message_at,
        })
        .collect();
    let mut keep = vec![false; rows.len()];
    for slot in group(&cands).into_iter().take(n) {
        match slot {
            Slot::One(i) => keep[i] = true,
            Slot::Stack(_, ms) => ms.into_iter().for_each(|i| keep[i] = true),
        }
    }
    let mut k = keep.into_iter();
    rows.into_iter()
        .filter(|_| k.next().unwrap_or(false))
        .collect()
}

/// Paging state of a list page (v20 D4): where the page started, how many raw rows it
/// covered and whether more follow.
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub offset: i64,
    pub size: i64,
    pub more: bool,
    /// Keyset cursor of the page's last raw row (fix WP-1): the tail asks `after=` it, with
    /// `n` = rows loaded so far; `None` = an `offset=` tail (search).
    pub next: Option<crate::db::keyset::Cursor>,
    /// Container lists: `messages.id` the first page was read at, so tails keep its stacks (`asof=`).
    pub asof: Option<i64>,
}

/// `li.more`: the tail that loads the next page when it scrolls into view.
pub fn more_tail(base: &str, f: &str, page: Page) -> Markup {
    let next = page.offset + page.size;
    let sep = if base.contains('?') { '&' } else { '?' };
    let mut url = match page.next {
        Some(c) => {
            let asof = page.asof.map(|a| format!("&asof={a}")).unwrap_or_default();
            format!("{base}{sep}after={}&n={next}{asof}", c.param())
        }
        None => format!("{base}{sep}offset={next}"),
    };
    if !f.is_empty() {
        url.push_str("&f=");
        url.push_str(&url_escape(f));
    }
    more_tail_url(&url, next, page.more)
}

/// The `li.more` tail that loads `url` (rows from position `next` on) when it scrolls into view.
pub fn more_tail_url(url: &str, next: i64, more: bool) -> Markup {
    html! {
        @if more {
            li.more hx-get=(url) hx-trigger="revealed" hx-swap="outerHTML" hx-target="this"
                data-next=(next) role="presentation" { span.more-text { "Loading more…" } }
        }
    }
}

/// Rows only (plus the next tail) for `?offset=n`.
pub fn list_page(
    rows: &[(ThreadRow, RowMeta)],
    container: &str,
    stacked: bool,
    tail: Markup,
) -> Markup {
    let now = crate::db::now_unix();
    html! { (list_items_in(rows, container, stacked, now, true)) (tail) }
}

pub fn thread_list(c: Container, rows: &[(ThreadRow, RowMeta)], total: i64) -> Markup {
    thread_list_in(c, rows, total, None, None, None)
}

/// `GET /containers/{name}` with quick filters.
pub fn thread_list_filtered(
    c: Container,
    rows: &[(ThreadRow, RowMeta)],
    bar: &FilterBar,
) -> Markup {
    thread_list_in(c, rows, bar.total, Some(bar), None, None)
}

/// [`thread_list_filtered`] with a trailing block (the "To be deleted" section, v16).
pub fn thread_list_with(
    c: Container,
    rows: &[(ThreadRow, RowMeta)],
    bar: &FilterBar,
    trailing: Option<Markup>,
) -> Markup {
    thread_list_in(c, rows, bar.total, Some(bar), trailing, None)
}

/// [`thread_list_with`] with paging: the head shows "100 of 2,431" and the list ends in `li.more`.
pub fn thread_list_paged(
    c: Container,
    rows: &[(ThreadRow, RowMeta)],
    bar: &FilterBar,
    trailing: Option<Markup>,
    page: Option<(Page, Markup)>,
) -> Markup {
    thread_list_in(c, rows, bar.total, Some(bar), trailing, page)
}

fn thread_list_in(
    c: Container,
    rows: &[(ThreadRow, RowMeta)],
    total: i64,
    bar: Option<&FilterBar>,
    trailing: Option<Markup>,
    page: Option<(Page, Markup)>,
) -> Markup {
    let now = crate::db::now_unix();
    let loaded = page
        .as_ref()
        .filter(|(p, _)| p.more)
        .map(|(p, _)| p.offset + p.size);
    html! {
        @let h = help::container(c);
        @if let Some(b) = bar { (list_head_filtered_of(label(c), &h.subtitle, b, loaded)) } @else { (list_head(label(c), &h.subtitle, total)) }
        // Not when a trailing section (To be deleted) holds the threads: the full-height empty
        // state would push it off screen and read as "nothing here" under a count of 6.
        @if rows.is_empty() && trailing.is_none() {
            @if let Some(b) = bar.filter(|b| b.active()) { (super::empty::filtered(&b.base)) }
            @else { (super::empty::view(c.as_str(), c.as_str(), &h.empty.0, &h.empty.1)) }
        }
        ul #threads.threads role="listbox" aria-label=(label(c)) tabindex="0" data-container=(c.as_str())
            data-loaded=[page.as_ref().map(|(p, _)| p.offset + p.size)] {
            (list_items_folded(rows, c.as_str(), true, now, true, LIST_FOLD))
            @if let Some((_, t)) = page { (t) }
        }
        @if let Some(t) = trailing { (t) }
    }
}

/// Cross-container list (Needs you, a label): not stacked, rows keep their own container.
#[allow(clippy::too_many_arguments)]
fn view_list(
    title: &str,
    view: &str,
    icon_name: &str,
    h: &help::Help,
    rows: &[(ThreadRow, RowMeta)],
    bar: Option<&FilterBar>,
    page: Markup,
    loaded: Option<i64>,
) -> Markup {
    let now = crate::db::now_unix();
    html! {
        @if let Some(b) = bar { (list_head_filtered_of(title, &h.subtitle, b, loaded)) } @else { (list_head(title, &h.subtitle, rows.len() as i64)) }
        @if rows.is_empty() {
            @if let Some(b) = bar.filter(|b| b.active()) { (super::empty::filtered(&b.base)) }
            @else { (super::empty::view(view, icon_name, &h.empty.0, &h.empty.1)) }
        }
        ul #threads.threads role="listbox" aria-label=(title) tabindex="0" data-container="" { (list_items_folded(rows, "", false, now, true, LIST_FOLD)) (page) }
    }
}

/// Cross-container list with its own blurb and empty state (snoozed, set aside).
pub fn state_list(
    view: &str,
    title: &str,
    blurb: &str,
    rows: &[(ThreadRow, RowMeta)],
    empty: (&str, &str, &str),
) -> Markup {
    let h = help::Help {
        tooltip: blurb.to_string(),
        subtitle: blurb.to_string(),
        empty: (empty.1.to_string(), empty.2.to_string()),
    };
    view_list(title, view, empty.0, &h, rows, None, html! {}, None)
}

/// `GET /view/needs-action`.
pub fn needs_action_list(rows: &[(ThreadRow, RowMeta)]) -> Markup {
    let h = help::needs_you();
    view_list(
        "Needs you",
        "needs-you",
        "flag",
        &h,
        rows,
        None,
        html! {},
        None,
    )
}

/// `GET /view/needs-action` with quick filters.
pub fn needs_action_list_filtered(rows: &[(ThreadRow, RowMeta)], bar: &FilterBar) -> Markup {
    view_list(
        "Needs you",
        "needs-you",
        "flag",
        &help::needs_you(),
        rows,
        Some(bar),
        html! {},
        None,
    )
}

/// `GET /view/needs-action` page 1 with paging.
pub fn needs_action_list_paged(
    rows: &[(ThreadRow, RowMeta)],
    bar: &FilterBar,
    page: (Page, Markup),
) -> Markup {
    let loaded = page.0.more.then_some(page.0.offset + page.0.size);
    view_list(
        "Needs you",
        "needs-you",
        "flag",
        &help::needs_you(),
        rows,
        Some(bar),
        page.1,
        loaded,
    )
}

/// `GET /dev`: dev threads stacked per repo / package. `rows` come stack-priority first
/// (see `web::dev_routes`); the stacks keep that order.
pub fn dev_list(rows: &[(ThreadRow, RowMeta)]) -> Markup {
    let now = crate::db::now_unix();
    html! {
        (list_head("Dev", "Developer notifications: CI, deploys, repos and packages. Move a conversation here from the command palette (Ctrl/⌘ K).", rows.len() as i64))
        @if rows.is_empty() {
            (super::empty::view("dev", "github", "No dev mail", "GitHub, CI, deploy and package notifications collect here."))
        }
        ul #threads.threads role="listbox" aria-label="Dev" tabindex="0" data-container="" { (list_items(rows, "", true, now)) }
    }
}

/// `GET /view/label?label=`.
pub fn label_list(name: &str, rows: &[(ThreadRow, RowMeta)]) -> Markup {
    view_list(
        name,
        "label",
        "tag",
        &help::label(name),
        rows,
        None,
        html! {},
        None,
    )
}

/// `GET /view/label?label=` with quick filters.
pub fn label_list_filtered(name: &str, rows: &[(ThreadRow, RowMeta)], bar: &FilterBar) -> Markup {
    view_list(
        name,
        "label",
        "tag",
        &help::label(name),
        rows,
        Some(bar),
        html! {},
        None,
    )
}

/// `GET /view/label?label=` page 1 with paging.
pub fn label_list_paged(
    name: &str,
    rows: &[(ThreadRow, RowMeta)],
    bar: &FilterBar,
    page: (Page, Markup),
) -> Markup {
    let loaded = page.0.more.then_some(page.0.offset + page.0.size);
    view_list(
        name,
        "label",
        "tag",
        &help::label(name),
        rows,
        Some(bar),
        page.1,
        loaded,
    )
}

/// `GET /view/project?p=` page 1 with paging: rows of every kind, unstacked.
pub fn project_list_paged(
    name: &str,
    rows: &[(ThreadRow, RowMeta)],
    bar: &FilterBar,
    page: (Page, Markup),
) -> Markup {
    let loaded = page.0.more.then_some(page.0.offset + page.0.size);
    let h = help::Help {
        tooltip: format!("Project {name}: conversations from every folder."),
        subtitle: format!(
            "Conversations in {name}, from every folder. Press Shift P to change projects."
        ),
        empty: (
            "No conversations".to_string(),
            "Add conversations with Shift P.".to_string(),
        ),
    };
    view_list(
        name,
        "project",
        "folder",
        &h,
        rows,
        Some(bar),
        page.1,
        loaded,
    )
}

/// Sender rules management (list + delete).
pub fn rules_view(rules: &[SenderRule]) -> Markup {
    html! {
        section #rules.pane-page {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Rules" }
                    p.muted { (help::rules().subtitle) }
                }
            }
            nav.tabs {
                a.tab href="#smart-rules" hx-get="/smart-rules" hx-target="#pane" { "Smart rules" }
                a.tab aria-current="page" { "Sender rules" }
            }
            @if rules.is_empty() {
                (empty_state("rules", &help::rules().empty.0, &help::rules().empty.1))
            } @else {
                div.table-wrap {
                    table.rules {
                        thead { tr { th { "Pattern" } th { "Action" } th { "Container" } th { "Added" } th { span.sr-only { "Actions" } } } }
                        tbody {
                            @for r in rules {
                                tr {
                                    td { code { (r.pattern) } }
                                    td { span class={"chip chip-" (r.action.as_str())} { (r.action.as_str()) } }
                                    td { (label(r.target_container)) }
                                    td.nowrap { (fmt_time(r.created_at)) }
                                    td.right {
                                        button.btn.btn-ghost.btn-sm hx-delete={"/rules/" (url_escape(&r.pattern))}
                                            hx-target="#pane" hx-confirm={"Delete rule " (r.pattern) "?"} { "Delete" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Hint shown when the search box is empty.
pub fn search_prompt() -> Markup {
    html! {
        (list_head("Search", "Search subjects, senders and message text.", 0))
        (empty_state("search", "Type to search", "Results appear as you type. Press Esc to go back."))
    }
}

/// `GET /search?q=` page 1 with the sort / filter chip bar (operators live in `q`), the ladder
/// notice and the `li.more` tail. Also the Gmail search page (`ctx.gmail`).
pub fn search_results_paged(
    q: &str,
    parsed: &crate::db::search_query::Query,
    hits: &[(SearchHit, RowMeta)],
    more: Markup,
    ctx: &super::search_templates::Ctx,
) -> Markup {
    search_results_in(q, parsed, hits, more, ctx)
}

/// Search rows for `?offset=n` (rows and tail only).
pub fn search_page(hits: &[(SearchHit, RowMeta)], more: Markup, words: &[String]) -> Markup {
    let now = crate::db::now_unix();
    html! {
        @for (h, m) in hits {
            @let ex = (!h.excerpt.is_empty()).then_some(h.excerpt.as_str());
            li role="option" id=(row_id(&h.thread)) aria-selected="false" { (search_row(h, m, ex, now, words)) }
        }
        (more)
    }
}

/// One result row: the ordinary row, then excerpt markers / hit words become `<mark>`.
fn search_row(h: &SearchHit, m: &RowMeta, ex: Option<&str>, now: i64, words: &[String]) -> Markup {
    let row = thread_row(&h.thread, m, ex, now, true).into_string();
    PreEscaped(super::search_templates::mark_row(&row, words))
}

fn search_results_in(
    q: &str,
    parsed: &crate::db::search_query::Query,
    hits: &[(SearchHit, RowMeta)],
    more: Markup,
    ctx: &super::search_templates::Ctx,
) -> Markup {
    use super::search_templates as st;
    let now = crate::db::now_unix();
    let gmail = ctx.gmail.as_ref();
    let filtered = gmail.is_none() && st::cleared(q).trim() != q.trim();
    let failed = gmail.is_some_and(|g| g.error.is_some());
    let retry = format!("/search?gmail=1&q={}", url_escape(q));
    html! {
        header.list-head {
            div {
                h1 { @if gmail.is_some() { "Gmail results" } @else { "Results" } @if !hits.is_empty() { " " span.list-n title="Newest first unless sorted otherwise" { (hits.len()) } } }
                p.muted { "for “" (q) "”" @if gmail.is_some() { " · searched in Gmail" } }
            }
        }
        @if gmail.is_none() {
            (st::notices(ctx))
            (st::bar(q, parsed))
        }
        @if let Some(g) = gmail {
            @if let Some(e) = &g.error {
                div.gmail-error role="alert" {
                    p { "Gmail search failed: " (e) }
                    button.btn.btn-ghost.gmail-retry type="button" data-busy-label="Searching Gmail…" hx-get=(retry) hx-target="#list" { "Retry" }
                }
            } @else if g.missing > 0 {
                p.muted.gmail-missing {
                    (g.missing) @if g.missing == 1 { " result is" } @else { " results are" } " not stored locally"
                }
            }
        }
        @if hits.is_empty() && !failed {
            @if gmail.is_some() { (super::empty::view("search", "search", "Nothing found in Gmail", "Gmail has no mail matching this search.")) }
            @else if filtered { (super::empty::filtered(&st::url(&st::cleared(q)))) }
            @else { (super::empty::view("search", "search", &help::search().empty.0, &help::search().empty.1)) }
        }
        ul #threads.threads role="listbox" aria-label="Search results" tabindex="0" {
            @for (n, (h, m)) in hits.iter().enumerate() {
                @let ex = (!h.excerpt.is_empty()).then_some(h.excerpt.as_str());
                li role="option" id=(row_id(&h.thread)) aria-selected=(n == 0) { (search_row(h, m, ex, now, &ctx.words)) }
            }
            (more)
        }
        @if !q.is_empty() {
            div.list-foot {
                @if gmail.is_some() {
                    button.btn.btn-ghost type="button" hx-get=(st::url(q)) hx-target="#list" { (icon("search")) "Search stored mail" }
                } @else {
                    button.btn.btn-ghost.gmail-search type="button" data-f="gmail" data-busy-label="Searching Gmail…" hx-get={"/search?gmail=1&q=" (url_escape(q))}
                        hx-target="#list" { (icon("search")) "Search Gmail instead" }
                }
            }
        }
    }
}

/// True when `h` has remote images that are (or would be) blocked. Stored HTML is already
/// sanitized at ingest (`src` moved to `data-src`), so check for that form as well.
pub fn has_blocked_images(h: &str) -> bool {
    // Tracking pixels never load, so they alone do not offer "Load images".
    trackers::defuse(h).contains(" data-src=\"") || block_remote_images(h) != h
}

pub use crate::imap::parse::block_remote_images;

/// "N trackers blocked" chip (hosts in the tooltip); empty when the message has none.
pub fn tracker_chip(hosts: &[String]) -> Markup {
    html! {
        @if !hosts.is_empty() {
            span.chip.chip-tracker title={"Tracking pixels removed, never loaded: " (hosts.join(", "))} {
                (icon("shield"))
                @if hosts.len() == 1 { "Tracker blocked" } @else { (hosts.len()) " trackers blocked" }
            }
        }
    }
}

/// CSP of the message frame; "Load images" (`images.ts`) widens `img-src` to `data: https:`.
const FRAME_CSP: &str = "default-src 'none'; img-src data: 'self'; style-src 'unsafe-inline'";

/// `<img src="cid:X">` -> `/messages/{gm_msgid}/cid/{X}` (served by `web/attachments.rs`).
fn rewrite_cid_images(h: &str, gm_msgid: i64) -> String {
    const SRC: &str = " src=\"cid:";
    let mut out = String::with_capacity(h.len());
    let mut rest = h;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tag_and_after = &rest[start..];
        let end = tag_and_after
            .find('>')
            .map_or(tag_and_after.len(), |i| i + 1);
        let tag = &tag_and_after[..end];
        let is_img = tag.len() > 4 && tag[..4].eq_ignore_ascii_case("<img");
        match (is_img, tag.find(SRC)) {
            (true, Some(i)) => {
                let v = i + SRC.len();
                match tag[v..].find('"') {
                    Some(len) => {
                        let cid = tag[v..v + len].replace("&amp;", "&");
                        let mut enc = String::new();
                        for b in cid.bytes() {
                            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                                enc.push(b as char);
                            } else {
                                enc.push_str(&format!("%{b:02X}"));
                            }
                        }
                        out.push_str(&format!(
                            "{} src=\"/messages/{gm_msgid}/cid/{enc}\"{}",
                            &tag[..i],
                            &tag[v + len + 1..]
                        ));
                    }
                    None => out.push_str(tag),
                }
            }
            _ => out.push_str(tag),
        }
        rest = &tag_and_after[end..];
    }
    out.push_str(rest);
    out
}

pub(crate) fn message_doc(h: &str, gm_msgid: i64) -> String {
    format!(
        "<!doctype html><meta charset=utf-8>\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{FRAME_CSP}\"><base target=_blank>\
         <style>body{{font:15px/1.6 system-ui,-apple-system,'Segoe UI',sans-serif;margin:16px 20px;color:#1d1f23;background:#fff;word-break:normal;overflow-wrap:break-word}}\
         th,td{{overflow-wrap:normal;min-width:min-content}}img{{max-width:100%;height:auto}}a{{color:#0b6b57}}</style>{}",
        rewrite_cid_images(
            &trackers::defuse(&block_remote_images(&crate::imap::parse::scrub_for_frame(
                h
            ))),
            gm_msgid
        )
    )
}

/// Sizing hints for a sandboxed frame (the client estimates its height from them):
/// visible text length, block-level breaks, and whether it has images or tables.
fn frame_hints(h: &str) -> (usize, usize, bool) {
    let (mut chars, mut in_tag) = (0, false);
    for c in h.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => chars += 1,
            _ => {}
        }
    }
    let lower = h.to_ascii_lowercase();
    let blocks = ["<p", "<br", "<li", "<div", "<tr", "<h"]
        .iter()
        .map(|t| lower.matches(t).count())
        .sum();
    let rich = lower.contains("<img") || lower.contains("<table");
    (chars, blocks, rich)
}

/// No visible text and no image / table (e.g. Apple Mail's empty `<div><br></div>` around
/// an attached PDF): the thread shows no frame.
fn blank_html(h: &str) -> bool {
    let lower = h.to_ascii_lowercase();
    if lower.contains("<img") || lower.contains("<table") {
        return false;
    }
    let mut in_tag = false;
    let text: String = h
        .chars()
        .filter(|&c| match c {
            '<' => {
                in_tag = true;
                false
            }
            '>' => {
                in_tag = false;
                false
            }
            _ => !in_tag,
        })
        .collect();
    text.replace("&nbsp;", " ")
        .replace('\u{a0}', " ")
        .trim()
        .is_empty()
}

/// Sandboxed HTML body plus, when remote images were blocked, a banner above it with the
/// one-click "load" button (`i`) and a per-sender opt-in.
fn message_frame(who: &str, from_addr: &str, h: &str, compact: bool, gm_msgid: i64) -> Markup {
    message_frame_in(who, from_addr, h, compact, false, gm_msgid)
}

/// `lazy`: the document waits in `data-srcdoc` until the folded message is opened (`fold.ts`).
fn message_frame_in(
    who: &str,
    from_addr: &str,
    h: &str,
    compact: bool,
    lazy: bool,
    gm_msgid: i64,
) -> Markup {
    let (chars, blocks, rich) = frame_hints(h);
    let blocked = has_blocked_images(h);
    html! {
        div.msg-frame {
            @if blocked {
                div.img-banner role="status" {
                    span.img-banner-text { (icon("image")) "Remote images are blocked." }
                    button.btn.btn-sm.load-images type="button" title="Load remote images (i)" {
                        "Load remote images" kbd aria-hidden="true" { "i" }
                    }
                    button.btn.btn-ghost.btn-sm.load-images-always type="button" data-sender=(from_addr.to_ascii_lowercase()) {
                        "Always from this sender"
                    }
                }
            }
            @if lazy {
                // Folded: the frame sits in an inert <template> (no browsing context is created
                // until the message is opened, `fold.ts`).
                template.fold-tpl {
                    iframe sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
                        title={"Message from " (who)}
                        data-chars=(chars) data-blocks=(blocks) data-rich=(u8::from(rich))
                        data-compact=[compact.then_some("1")] data-sender=(from_addr.to_ascii_lowercase())
                        data-srcdoc=(message_doc(h, gm_msgid)) {}
                }
            } @else {
                iframe sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
                    title={"Message from " (who)}
                    data-chars=(chars) data-blocks=(blocks) data-rich=(u8::from(rich))
                    data-compact=[compact.then_some("1")] data-sender=(from_addr.to_ascii_lowercase())
                    srcdoc=(message_doc(h, gm_msgid)) {}
            }
        }
    }
}

pub(super) fn back_button() -> Markup {
    html! {
        button.btn.btn-ghost.btn-icon.back type="button" data-back aria-label="Back to list" { (icon("back")) }
    }
}

fn tool(icon_name: &str, text: &str, key: &str) -> Markup {
    html! { (icon(icon_name)) span.label { (text) } kbd aria-hidden="true" { (key) } }
}

/// Threads of at least this many messages fold their read messages (v20 D4).
const FOLD_MIN: usize = 4;

/// Which messages of a thread render folded: only in threads of [`FOLD_MIN`]+ messages, never
/// the last and never an unread one. Mirrored by `web/src/fold-core.ts`.
pub(crate) fn fold_flags(messages: &[MessageRow]) -> Vec<bool> {
    let n = messages.len();
    messages
        .iter()
        .enumerate()
        .map(|(i, m)| n >= FOLD_MIN && i + 1 < n && m.is_read)
        .collect()
}

/// One-line preview of a folded message.
fn fold_line(m: &MessageRow) -> String {
    let t: String = m.body_text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut it = t.chars();
    let head: String = it.by_ref().take(140).collect();
    if it.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

#[allow(clippy::too_many_arguments)]
pub fn thread_view(
    t: &ThreadRow,
    messages: &[MessageRow],
    reply_from: &str,
    labels: &[String],
    needs: bool,
    me: &[String],
    sent: &[i64],
    atts: &HashMap<i64, Vec<AttachmentRow>>,
    projects: &[String],
) -> Markup {
    let now = crate::db::now_unix();
    let cont = t.container.parse::<Container>().ok();
    let last = messages.len().saturating_sub(1);
    let folds = fold_flags(messages);
    let dev = messages
        .first()
        .and_then(|m| devmail::parse(&m.from_addr, &m.subject, &t.snippet));
    let blocked_images = messages.iter().any(|m| {
        m.body_html_clean
            .as_deref()
            .is_some_and(|h| !h.trim().is_empty() && has_blocked_images(h))
    });
    html! {
        article.thread data-thrid=(t.gm_thrid)
            data-container=(if labels.iter().any(|l| l == crate::db::thread_state::TODO_LABEL) { "todo" } else { t.container.as_str() })
            data-from=(reply_from)
            data-delete-on=[delete_on(labels).map(|d| d.0)]
            data-labels=(labels_json(labels)) data-projects=(labels_json(projects)) data-needs=[needs.then_some("1")] {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { (subject_or_default(&t.subject)) }
                    p.muted {
                        @if let Some(c) = cont { span.chip { (icon(c.as_str())) (label(c)) } }
                        (dev_chip(dev.as_ref(), needs))
                        @for p in projects { (super::project_templates::header_chip(p)) }
                        @for l in labels { (label_chip(l)) }
                        span { (messages.len()) @if messages.len() == 1 { " message" } @else { " messages" } }
                    }
                }
            }
            div.toolbar role="toolbar" aria-label="Thread actions" {
                div.tb-main {
                    button.btn.btn-primary data-action="reply" hx-get={"/compose?thread=" (t.gm_thrid)} hx-target="#pane" title="Reply (r)" {
                        (tool("reply", "Reply", "r"))
                    }
                    button.btn type="button" data-action="archive" data-act="done" title="Mark done (e)" {
                        (tool("done", "Done", "e"))
                    }
                    button.btn type="button" data-action="waiting" data-act="waiting" title="Move to Waiting (w)" {
                        (tool("waiting", "Waiting", "w"))
                    }
                    button.btn type="button" data-act="label" title="Label (l)" {
                        (tool("tag", "Label", "l"))
                    }
                    button.btn type="button" data-act="trash" title="Delete (#)" {
                        (tool("trash", "Delete", "#"))
                    }
                }
                span.tb-sep aria-hidden="true" {}
                div.tb-extra {
                    button.btn.btn-ghost type="button" data-act="kaihuman" title="Todo in kaihuman (p)" aria-label="Todo in kaihuman" {
                        (icon("out")) span.label { "kaihuman" }
                    }
                    button.btn.btn-ghost type="button" data-act="project" title="Project (Shift P)" aria-label="Project" {
                        (icon("folder")) span.label { "Project" }
                    }
                    button.btn.btn-ghost type="button" data-act="export-github" title="Export to a GitHub repository" aria-label="Export to GitHub" {
                        (icon("git")) span.label { "GitHub" }
                    }
                    @if blocked_images {
                        button.btn.btn-ghost type="button" data-act="load-images" title="Load remote images (i)" aria-label="Load remote images" {
                            (icon("image")) span.label { "Images" }
                        }
                    }
                }
                button.btn.btn-ghost.more type="button" data-palette title="More actions (Ctrl/Cmd+K)" aria-label="More actions" {
                    (icon("command")) span.label { "More" }
                }
            }
            div.thread-body tabindex="-1" {
            div.invites { (PreEscaped("<!--slot:invites-->")) }
            ol.messages {
                @for (i, m) in messages.iter().enumerate() {
                    @let own_addr = me.iter().any(|a| a.eq_ignore_ascii_case(&m.from_addr));
                    @let mine = own_addr && sent.contains(&m.gm_msgid);
                    @let spoofed = own_addr && !mine;
                    @let who = if spoofed { m.from_addr.as_str() } else { display_name(&m.from_name, &m.from_addr) };
                    li.message.latest[i == last].mine[mine].folded[folds[i]] data-i=(i) tabindex=[folds[i].then_some("-1")] {
                        div.meta {
                            @if mine { (avatar_me()) } @else { (avatar(who, &m.from_addr)) }
                            div.who {
                                strong { @if mine { span.sender-me { "You" } } @else { (who) } }
                                a.addr href={"/search?q=from:" (url_escape(&m.from_addr))} data-from-sender=(m.from_addr) title="All mail from this sender" { (m.from_addr) }
                                @if spoofed { (claims_me_chip()) }
                                @if i > 0 && !own_addr && crate::triage::rules::is_new_sender(messages[..i].iter().map(|e| e.from_addr.as_str()), &m.from_addr) {
                                    span.chip.chip-warn title="This address has not written earlier in this thread" { (icon("shield")) "New sender in this conversation" }
                                }
                                @if let Some(h) = m.body_html_clean.as_deref() { (tracker_chip(&trackers::find(h))) }
                                @if !m.to_addrs.is_empty() {
                                    span.to { "to " (m.to_addrs.join(", ")) }
                                }
                            }
                            div.when {
                                @if m.has_attachments { span.clip title="Has attachments" { (icon("clip")) } }
                                time datetime=(iso(m.received_at)) data-ts=(m.received_at) data-long title=(fmt_time(m.received_at)) {
                                    (rel_time(m.received_at, now))
                                }
                            }
                        }
                        @if folds[i] { button.fold-line type="button" data-fold-open title="Open message (o)" { (fold_line(m)) } }
                        (link_warning(m))
                        @match m.body_html_clean.as_deref() {
                            Some(h) if !blank_html(h) => {
                                (message_frame_in(who, &m.from_addr, h, false, folds[i], m.gm_msgid))
                            }
                            _ if m.body_text.trim().is_empty() => {}
                            _ => { div.body-text { (m.body_text) } }
                        }
                        @if let Some(list) = atts.get(&m.gm_msgid) { (attachment_list(m.gm_msgid, list)) }
                    }
                }
            }
            div.ai-slot hx-get={"/threads/" (t.gm_thrid) "/ai"} hx-trigger="load" {}
            div.state-slot { (PreEscaped("<!--slot:state-->")) }
            div.unsub-slot { (PreEscaped("<!--slot:unsub-->")) }
            // Reply under the thread (v22 WP-B, `islands/actions.ts::reply`).
            div #reply-slot {}
            }
        }
    }
}

/// Read-only preview of a thread (latest message, sanitized HTML in the sandboxed frame, else text); does not mark it read.
pub fn thread_preview(t: &ThreadRow, messages: &[MessageRow]) -> Markup {
    let now = crate::db::now_unix();
    let latest = messages.last();
    let body: String = latest
        .map(|m| m.body_text.as_str())
        .unwrap_or("")
        .to_string();
    let cut = body.chars().count() > 2000;
    let body: String = body.chars().take(2000).collect();
    html! {
        article.preview data-thrid=(t.gm_thrid) {
            header.preview-head {
                h2 { (subject_or_default(&t.subject)) }
                p.muted {
                    @if let Some(m) = latest {
                        @let who = display_name(&m.from_name, &m.from_addr);
                        (avatar(who, &m.from_addr)) " " strong { (who) } " · "
                        (time_el(m.received_at, now)) " · "
                    }
                    (messages.len()) @if messages.len() == 1 { " message" } @else { " messages" }
                }
            }
            div.preview-scroll {
                @if let Some(m) = latest { (link_warning(m)) }
                @match latest.and_then(|m| m.body_html_clean.as_deref().filter(|h| !h.trim().is_empty()).map(|h| (m, h))) {
                    Some((m, h)) => { div.preview-body.preview-html { (message_frame(display_name(&m.from_name, &m.from_addr), &m.from_addr, h, true, m.gm_msgid)) } }
                    None => { div.preview-body { (body) @if cut { "…" } } }
                }
            }
            footer.preview-foot.muted.small {
                kbd { "↵" } " open · " kbd { "e" } " done · " kbd { "v" } " hide preview"
            }
        }
    }
}

pub struct ComposeInit<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub cc: &'a str,
    pub subject: &'a str,
    pub thread: Option<i64>,
    /// Reply view extras (mode, quote, context); `None` for a new message.
    pub reply: Option<&'a super::reply_templates::ReplyCtx<'a>>,
    /// Attachments of the message a forward would carry (download order); chips the user can
    /// remove, shown by the attachments island in forward mode only.
    pub fwd_files: &'a [crate::db::attachments::AttachmentRow],
    /// Reply under the thread (v22 WP-B): `form#compose.inline`, no pane head, no context card,
    /// a "Full editor" button. Ignored without `reply`.
    pub inline: bool,
    /// New mail opened from the Drafts list: the server draft key (`new:<id>`), else empty.
    pub draft: &'a str,
    /// Text the body starts with (an agent draft); empty for ordinary forms.
    pub body: &'a str,
    /// Agent draft (banner, first-contact ticks, `agent_draft` field).
    pub agent: Option<&'a super::agent_draft_routes::AgentInit>,
}

/// "Sends via Gmail SMTP as x; lands in Gmail Sent" for one identity.
fn from_hint(i: &Identity, providers: &BTreeMap<String, ProviderConfig>) -> String {
    match providers.get(&i.provider) {
        Some(ProviderConfig::GmailSmtp { .. }) => {
            format!("Sends via Gmail SMTP as {}; lands in Gmail Sent", i.email)
        }
        Some(p) => format!(
            "Sends via {} as {}; a copy is added to Gmail Sent",
            p.label(),
            i.email
        ),
        None => format!("Sends as {}", i.email),
    }
}

/// Muted text after the From chip: the address (when the option shows a name) and the provider.
fn from_via(i: &Identity, providers: &BTreeMap<String, ProviderConfig>) -> String {
    let via = providers
        .get(&i.provider)
        .map(|p| format!("via {}", p.label()));
    match (i.name.is_empty(), via) {
        (true, Some(v)) => v,
        (true, None) => String::new(),
        (false, Some(v)) => format!("{} · {v}", i.email),
        (false, None) => i.email.clone(),
    }
}

/// Attachments area of the compose form (`islands/attachments.ts`): hidden `atts` / `fwd_drop`,
/// Attach button, file input, list, the forwarded original's chips and an icon template.
fn attach_block(fwd: &[crate::db::attachments::AttachmentRow]) -> Markup {
    use super::attachment_templates::{human_size, icon_kind};
    html! {
        div.attach data-island="attachments" {
            input type="hidden" name="atts" value="";
            input type="hidden" name="fwd_drop" value="";
            div.attach-bar {
                button.btn.btn-ghost.attach-btn type="button" data-attach-pick title="Attach files (Ctrl/⌘ Shift A)" {
                    (icon("clip")) "Attach"
                }
                input.attach-input type="file" multiple hidden data-attach-input aria-label="Attach files";
                span.muted.small data-attach-msg role="status" aria-live="polite" {}
            }
            ul.att-list data-att-list aria-label="Attachments" {}
            @if !fwd.is_empty() {
                ul.att-list.att-fwd data-att-fwd hidden aria-label="Attachments of the original" {
                    @for a in fwd {
                        li.att-item data-fwd=(a.idx) data-size=(a.size.unwrap_or(0)) {
                            (icon(icon_kind(&a.filename, a.content_type.as_deref())))
                            span.att-name { (a.filename) }
                            @if let Some(n) = a.size { span.att-size { (human_size(n)) } }
                            button.att-x type="button" data-att-drop aria-label={"Remove " (a.filename)} title="Remove" { (icon("x")) }
                        }
                    }
                }
            }
            template data-att-icons {
                @for k in ["image", "pdf", "archive", "sheet", "doc", "file"] {
                    span data-kind=(k) { (icon(k)) }
                }
                span data-kind="x" { (icon("x")) }
            }
        }
    }
}

pub fn compose(
    identities: &[Identity],
    providers: &BTreeMap<String, ProviderConfig>,
    init: &ComposeInit<'_>,
) -> Markup {
    compose_in(identities, providers, init, None)
}

/// [`compose`] with the "Project" row: `(project names, preselected name)`; `None` = no row.
pub fn compose_in(
    identities: &[Identity],
    providers: &BTreeMap<String, ProviderConfig>,
    init: &ComposeInit<'_>,
    projects: Option<(&[String], &str)>,
) -> Markup {
    let current = identities
        .iter()
        .find(|i| i.email.eq_ignore_ascii_case(init.from))
        .or(identities.first());
    use super::reply_templates as rt;
    use crate::sender::quote::{Mode, Quote};
    let title = match init.reply.map(|r| r.mode) {
        Some(Mode::Forward) => "Forward",
        Some(Mode::ReplyAll) => "Reply all",
        Some(Mode::Reply) => "Reply",
        None => "New message",
    };
    let whose = init.reply.map(|r| {
        let own = identities
            .iter()
            .any(|i| i.email.eq_ignore_ascii_case(r.last.from_addr.trim()));
        rt::whose(r, own)
    });
    let inline = init.inline && init.reply.is_some();
    let summary = rt::summary(
        init.reply.map_or(Mode::Reply, |r| r.mode),
        Quote::Below,
        whose.as_deref(),
        init.reply.is_some_and(|r| r.last.has_attachments),
    );
    html! {
        form #compose.pane-page.cx.inline[inline] hx-post="/send" hx-target="#toast-root" hx-swap="innerHTML" {
            @if !inline {
                header.pane-head {
                    (back_button())
                    div.pane-title { h1 { (title) } }
                }
            }
            div.sheet {
                @if let Some(t) = init.thread { input type="hidden" name="thread" value=(t); }
                @if (init.thread.is_none() || init.agent.is_some()) && !init.draft.is_empty() { input type="hidden" name="draft" value=(init.draft); }
                @if let Some(a) = init.agent { (super::agent_draft_routes::banner(a)) }
                @if let (Some(r), Some(w)) = (init.reply, &whose) { (rt::head(r, w, inline)) }
                // Envelope (who): From, To (+ Cc / Bcc toggles), Cc, Bcc, Subject.
                div.cx-env {
                    div.cx-from {
                        label.row { span { "From" }
                            select name="from" {
                                @for i in identities {
                                    @let prov = providers.get(&i.provider);
                                    option value=(i.email) selected[i.email.eq_ignore_ascii_case(init.from)] data-hint=(from_hint(i, providers))
                                        data-att-limit=(prov.map_or(25 * 1024 * 1024, ProviderConfig::max_attachment_bytes))
                                        data-att-provider=(prov.map_or("Gmail", ProviderConfig::label))
                                        data-via=(from_via(i, providers)) {
                                        @if i.name.is_empty() { (i.email) } @else { (i.name) }
                                    }
                                }
                            }
                            span.cx-via data-cx-via { @if let Some(i) = current { (from_via(i, providers)) } }
                            button.cx-i type="button" data-cx-hint aria-expanded="false" aria-controls="cx-from-hint"
                                aria-label="About this address" title="About this address" { (icon("info")) }
                        }
                        @if let Some(i) = current {
                            div.from-hint #cx-from-hint {
                                p.muted.small data-from-hint data-island="signature" data-reply=(init.thread.is_some()) { (from_hint(i, providers)) }
                                a.muted.small.sig-link href="/signatures" hx-get="/signatures" hx-target="#pane" { "Edit signatures" }
                                a.muted.small.sig-link href="/identities" hx-get="/identities" hx-target="#pane" { "Sending addresses" }
                            }
                        }
                    }
                    label.row.cx-to { span { "To" } input name="to" type="text" value=(init.to) autocomplete="off" data-recipients required;
                        span.cx-tog {
                            button type="button" data-cx-show="cc" aria-expanded="false" title="Add Cc" { "Cc" }
                            button type="button" data-cx-show="bcc" aria-expanded="false" title="Add Bcc" { "Bcc" }
                            @if inline {
                                button type="button" data-cx-details aria-expanded="false" title="From, subject and options" { "Details" }
                            }
                        }
                    }
                    label.row.cx-cc { span { "Cc" } input name="cc" type="text" value=(init.cc) autocomplete="off" placeholder=" " data-recipients; }
                    label.row.cx-bcc { span { "Bcc" } input name="bcc" type="text" autocomplete="off" placeholder=" " data-recipients; }
                    @if init.thread.is_none() {
                        label.row.separate-row hidden data-separate {
                            span {}
                            span.separate-opt { input type="checkbox" name="separate" value="1"; " Send separately" }
                        }
                        p.muted.small.separate-hint hidden data-separate-hint { "Each recipient gets their own email; replies stay separate" }
                    }
                    label.row.cx-subject { span.sr-only { "Subject" } input name="subject" type="text" value=(init.subject) placeholder="Subject"; }
                }
                // Options (how): Project, Follow up.
                @if projects.is_some() || init.thread.is_some() {
                    div.cx-opts {
                        @if let Some((all, sel)) = projects { (super::project_templates::compose_row(all, sel)) }
                        @if init.thread.is_some() { (super::state_templates::remind_row()) }
                    }
                }
                // Body (what): the text, then the files as the field's last line. Resend `fill()`
                // splices its block right after the textarea, so it lands in here too.
                div.cx-body {
                    textarea name="body" rows=(if inline { 6 } else { 9 }) placeholder="Write your message. Markdown works." aria-label="Message" data-island="composer" { (init.body) }
                    (attach_block(init.fwd_files))
                }
                // Signature slot (UI): a signature block goes here, between the body and the quote.
                @if let Some(r) = init.reply { (rt::quote_card(r, inline)) }
                footer.sheet-foot {
                    div.cx-send {
                        button.btn.btn-primary type="submit" title="Send  Ctrl/⌘ ↵" { (icon("send")) "Send" }
                        (super::compose_extra_templates::send_later())
                    }
                    div.cx-status {
                        (rt::summary_line(&summary))
                        @if inline {
                            button.btn.btn-ghost.btn-sm type="button" data-full-editor title="Open this reply in the full editor" { (icon("out")) "Full editor" }
                        }
                        span.cx-keys.muted.small { kbd { "Ctrl/⌘ ↵" } " send · " kbd { "Esc" } " close (draft kept) · undo for a few seconds after sending" }
                    }
                }
            }
        }
    }
}

pub fn toast(outbox_id: &str, secs: i64) -> Markup {
    html! {
        div.toast role="status" data-island="undo-toast" data-outbox-id=(outbox_id) data-seconds=(secs) { "Sending…" }
    }
}

pub fn note(msg: &str) -> Markup {
    html! {
        div.pane-note role="status" {
            span.empty-icon { (icon("check")) }
            p.note { (msg) }
            p.muted { "Press j / k to pick the next conversation." }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_boxes_take_focus_so_list_keys_work() {
        // Without a tabindex the focus guard in main.ts fails and cascivo puts focus on the
        // Screener's "Allow into" select, where y / b / e do nothing (v22 merge).
        let s = screener_list(&[], 0).into_string();
        assert!(
            s.contains(r#"<ul class="threads screener" id="threads" tabindex="-1""#),
            "{s}"
        );
        assert!(dev_list(&[]).into_string().contains(r#"tabindex="0""#));
    }

    #[test]
    fn message_doc_drops_tracker_sources_and_chip_names_hosts() {
        let h = r#"<p>x</p><img src="data:x" data-src="https://a.sendgrid.net/wf/open?u=1" width="1" height="1"><img src="data:x" data-src="https://cdn.example/a.png">"#;
        let doc = message_doc(h, 1);
        assert!(!doc.contains("sendgrid"), "{doc}");
        assert!(doc.contains("cdn.example/a.png"), "{doc}");
        let chip = tracker_chip(&trackers::find(h)).into_string();
        assert!(
            chip.contains("Tracker blocked") && chip.contains("a.sendgrid.net"),
            "{chip}"
        );
        assert!(tracker_chip(&[]).into_string().is_empty());
    }

    #[test]
    fn head_links_versioned_css() {
        let h = head("x").into_string();
        assert!(h.contains("/assets/app.css"), "{h}");
        assert!(h.contains(r#"rel="icon" href="/favicon.svg""#), "{h}");
        assert!(
            h.contains(r#"rel="apple-touch-icon" href="/apple-touch-icon.png""#),
            "{h}"
        );
        if super::super::Assets::get("assets/app.css").is_some() {
            assert!(h.contains("/assets/app.css?v="), "{h}");
        }
    }

    #[test]
    fn compose_from_shows_provider_and_selected_default() {
        let cfg = crate::config::Config::from_toml_str(
            "[gmail]\nusername=\"me@gmail.com\"\n[providers.r]\ntype=\"resend\"\napi_key_env=\"K\"\n\
             [[identities]]\nemail=\"a@b.com\"\nname=\"Ann\"\nprovider=\"r\"\n",
        )
        .unwrap();
        let init = ComposeInit {
            from: &cfg.default_identity().unwrap().email,
            to: "",
            cc: "",
            subject: "",
            thread: None,
            reply: None,
            fwd_files: &[],
            inline: false,
            draft: "",
            body: "",
            agent: None,
        };
        let h = compose(&cfg.identities, &cfg.providers, &init).into_string();
        // Option text = name (or address); address + provider in `data-via` / `span.cx-via`.
        assert!(
            h.contains(r#"data-via="via Gmail">me@gmail.com</option>"#),
            "{h}"
        );
        assert!(
            h.contains(r#"data-via="a@b.com · via Resend">Ann</option>"#),
            "{h}"
        );
        assert!(
            h.contains(r#"<span class="cx-via" data-cx-via>via Gmail</span>"#),
            "{h}"
        );
        assert!(!h.contains("&lt;"), "no angle-bracket labels: {h}");
        assert!(
            h.contains(r#"value="me@gmail.com" selected data-hint"#),
            "{h}"
        );
        assert!(!h.contains(r#"value="a@b.com" selected"#), "{h}");
        assert!(
            h.contains("Sends via Gmail SMTP as me@gmail.com; lands in Gmail Sent"),
            "{h}"
        );
        assert!(h.contains("data-from-hint"), "{h}");
    }

    #[test]
    fn time_format() {
        assert_eq!(fmt_time(0), "1970-01-01 00:00");
        assert_eq!(fmt_time(1_700_000_000), "2023-11-14 22:13");
    }

    #[test]
    fn relative_time() {
        let now = 1_700_000_000; // Tue 2023-11-14 22:13 UTC
        assert_eq!(rel_time(now - 5, now), "now");
        assert_eq!(rel_time(now - 600, now), "10min ago");
        assert_eq!(rel_time(now - 3600, now), "~ 1h ago");
        assert_eq!(rel_time(now - 5 * 3600 - 2400, now), "~ 6h ago");
        assert_eq!(rel_time(now - 20 * 3600, now), "~ 20h ago"); // 02:13 the same day
        assert_eq!(rel_time(now - 86_400, now), "yesterday 10:13pm");
        assert_eq!(
            rel_time(now - 86_400 - 20 * 3600 - 780, now),
            "yesterday 2am"
        );
        assert_eq!(rel_time(now - 2 * 86_400 - 20 * 3600 - 780, now), "Sun 2am");
        assert_eq!(rel_time(now - 3 * 86_400, now), "Sat 10:13pm");
        assert_eq!(rel_time(now - 30 * 86_400, now), "Oct 15");
        assert_eq!(rel_time(now - 400 * 86_400, now), "Oct 10, 2022");
        assert_eq!(iso(now), "2023-11-14T22:13Z");
    }

    #[test]
    fn deep_link_rewrites_shell() {
        let s = shell().into_string();
        let d = deep_link_shell(&s, Container::Waiting, 42);
        assert!(d.contains(r#"hx-get="/containers/waiting""#), "{d}");
        assert!(
            d.contains(r#"<main id="pane" hx-get="/threads/42" hx-trigger="load">"#),
            "{d}"
        );
        assert_eq!(url_escape("@a.b+c"), "%40a.b%2Bc");
        let l = list_shell(&s, Container::Screener);
        assert!(l.contains(r#"hx-get="/containers/screener""#), "{l}");
    }

    fn cand(key: Option<&str>, needs: bool, ts: i64) -> Cand {
        Cand {
            key: key.map(Into::into),
            needs,
            ts,
        }
    }

    #[test]
    fn grouping_threshold_order_and_needs_first() {
        let c = [
            cand(None, false, 90),
            cand(Some("github:a/b"), false, 80),
            cand(Some("domain:x.y"), false, 70),
            cand(Some("github:a/b"), true, 60),
            cand(Some("domain:x.y"), false, 50),
            cand(Some("github:a/b"), false, 40),
            cand(Some("npm"), false, 30),
        ];
        // Stacks sit at their newest member; single-member keys stay plain rows.
        assert_eq!(
            group(&c),
            vec![
                Slot::One(0),
                Slot::Stack("github:a/b".into(), vec![3, 1, 5]),
                Slot::Stack("domain:x.y".into(), vec![2, 4]),
                Slot::One(6),
            ]
        );
        // Stack position follows the newest member even when the list is unsorted.
        let u = [
            cand(None, false, 5),
            cand(Some("npm"), false, 1),
            cand(Some("npm"), false, 9),
        ];
        assert_eq!(
            group(&u),
            vec![Slot::One(0), Slot::Stack("npm".into(), vec![2, 1])]
        );
    }

    fn row(id: i64, subject: &str, snippet: &str, unread: i64) -> ThreadRow {
        ThreadRow {
            gm_thrid: id,
            subject: subject.into(),
            snippet: snippet.into(),
            last_message_at: 1_700_000_000 - id,
            unread_count: unread,
            container: "needs-answer".into(),
            kaihuman_ref: None,
            suggest_feed: false,
        }
    }

    fn meta(name: &str, addr: &str) -> RowMeta {
        RowMeta {
            from_name: name.into(),
            from_addr: addr.into(),
            messages: 1,
            ..RowMeta::default()
        }
    }

    fn grp(kind: &str, key: &str, title: &str) -> Option<Group> {
        Some(Group {
            kind: kind.into(),
            key: key.into(),
            title: title.into(),
        })
    }

    #[test]
    fn long_lists_draw_the_first_items_and_keep_the_rest_for_later() {
        let rows: Vec<_> = (1..=30)
            .map(|i| {
                (
                    row(i, &format!("S{i}"), "", 0),
                    meta("A", &format!("a{i}@x.com")),
                )
            })
            .collect();
        let h = thread_list(Container::NeedsAnswer, &rows, 30).into_string();
        let (now, later) = h.split_once("<template data-later>").expect("later items");
        assert_eq!(now.matches("<li ").count(), LIST_FOLD, "{now}");
        assert_eq!(later.matches("<li ").count(), 30 - LIST_FOLD);
        // One cursor start only: the first item, not the first one after the fold.
        assert_eq!(h.matches(r#"aria-selected="true""#).count(), 1);
        assert!(now.contains(r#"aria-selected="true""#));
        // Short lists have no template.
        let h = thread_list(Container::NeedsAnswer, &rows[..LIST_FOLD], 20).into_string();
        assert!(!h.contains("<template"), "{h}");
    }

    #[test]
    fn delete_labels_become_a_chip_not_label_chips() {
        let mut m = meta("Dana", "d@x.com");
        m.labels = vec![
            "To be deleted".into(),
            "Delete/2027-03-14".into(),
            "Work".into(),
        ];
        let a = thread_row(&row(1, "S", "x", 0), &m, None, 0, true).into_string();
        assert!(a.contains(r#"data-delete-on="2027-03-14""#), "{a}");
        assert!(
            a.contains(r#"<span class="chip chip-delete" title="Deletes on 2027-03-14">Deletes 14 Mar</span>"#),
            "{a}"
        );
        assert!(
            !a.contains(">To be deleted<") && !a.contains(">Delete/2027-03-14<"),
            "{a}"
        );
        assert!(a.contains(">Work<"), "{a}");
    }

    #[test]
    fn rows_carry_no_row_actions_except_invites() {
        let t = row(1, "S", "x", 0);
        let a = thread_row(&t, &meta("Dana", "d@x.com"), None, 0, true).into_string();
        assert!(
            !a.contains("row-actions") && !a.contains("data-act="),
            "{a}"
        );
        assert!(a.contains(r#"data-container="needs-answer""#), "{a}");
        assert!(
            a.contains(r#"<span class="pick-box" aria-hidden="true"></span>"#),
            "{a}"
        );
        // Stack head and members.
        let g = Group {
            kind: "github".into(),
            key: "github:a/b".into(),
            title: "a/b".into(),
        };
        let rows = vec![
            (row(1, "A", "x", 0), meta("G", "n@github.com")),
            (row(2, "B", "x", 0), meta("G", "n@github.com")),
        ];
        let devs = vec![None, None];
        let s = stack_item(&g, &[0, 1], &rows, &devs, "needs-answer", 0, true).into_string();
        assert!(
            !s.contains("row-actions") && !s.contains("data-act="),
            "{s}"
        );
        // Unanswered invite row keeps the overlay.
        let mut m = meta("Org", "o@x.example");
        m.invite = Some(RowInvite {
            gm_msgid: 5,
            kind: InviteKind::Invite,
            uid: "u".into(),
            when_text: String::new(),
            when_iso: String::new(),
            rsvp: None,
            reply: None,
            answerable: true,
            cal_event_id: None,
        });
        let h = thread_row(&t, &m, None, 0, true).into_string();
        assert!(h.contains(r#"class="row-actions" data-set="cal""#), "{h}");
    }

    #[test]
    fn list_rows_stay_small() {
        let rows: Vec<(ThreadRow, RowMeta)> = (0..100)
            .map(|i| {
                let t = row(
                    1000 + i,
                    "Your weekly summary of activity in the project workspace for review",
                    "Hi Sam, here is what happened this week in the workspace: three new comments, two merged changes and one release candidate waiting for you to look at it today.",
                    i % 2,
                );
                let mut m = meta("Dana Example", "dana@example.com");
                m.labels = vec!["Project".into(), "Receipts".into()];
                m.category = Some(SenderCategory {
                    category: crate::db::categories::Category::Dev,
                    source: crate::db::categories::Source::Auto,
                });
                m.sender_count = 12;
                m.messages = 3;
                (t, m)
            })
            .collect();
        let h = thread_list(Container::NeedsAnswer, &rows, 100).into_string();
        let per = h.len() / 100;
        eprintln!("list bytes: {} total, ~{per} per row", h.len());
        assert!(h.len() < 150_000, "{} bytes", h.len());
    }

    #[test]
    fn invite_rows_get_two_overlay_sets() {
        let mut m = meta("Org", "o@x.example");
        m.invite = Some(RowInvite {
            gm_msgid: 5,
            kind: InviteKind::Invite,
            uid: "u".into(),
            when_text: String::new(),
            when_iso: String::new(),
            rsvp: None,
            reply: None,
            answerable: true,
            cal_event_id: None,
        });
        let t = row(7, "S", "x", 0);
        let h = thread_row(&t, &m, None, 0, true).into_string();
        assert!(h.contains(r#"class="row-actions" data-set="cal""#), "{h}");
        assert!(!h.contains("rsvp-row"), "{h}");
        assert_eq!(h.matches("data-answer=").count(), 3);
        assert_eq!(h.matches("data-set-toggle=").count(), 2);
        assert!(h.contains(r#"class="set-mail""#));
        m.invite.as_mut().unwrap().rsvp = Some(crate::ics::PartStat::Accepted);
        let h = thread_row(&t, &m, None, 0, true).into_string();
        assert!(h.contains(r#"data-set="mail""#), "{h}");
        let plain = thread_row(&t, &meta("A", "a@b.example"), None, 0, true).into_string();
        assert!(!plain.contains("data-set"), "{plain}");
    }

    #[test]
    fn my_own_mail_reads_as_you() {
        let mut m = meta("Sam Example", "me@example.com");
        m.mine = true;
        let t = row(9, "S", "x", 0);
        let h = thread_row(&t, &m, None, 0, true).into_string();
        assert!(
            h.contains("thread-row mine")
                && h.contains(r#"class="sender-me">You<"#)
                && h.contains("avatar me"),
            "{h}"
        );
        assert!(!h.contains("Sam Example"), "{h}");
    }

    #[test]
    fn forged_own_mail_shows_the_address_and_a_warning() {
        let mut m = meta("Sam Example", "me@example.com");
        m.spoofed = true;
        let t = row(9, "S", "x", 0);
        let h = thread_row(&t, &m, None, 0, true).into_string();
        assert!(
            h.contains("chip-warn")
                && h.contains("Claims to be you")
                && h.contains("me@example.com"),
            "{h}"
        );
        assert!(
            !h.contains("sender-me") && !h.contains("thread-row mine"),
            "{h}"
        );
    }

    #[test]
    fn thread_view_marks_only_proven_own_mail_as_you() {
        let m = MessageRow {
            id: 1,
            gm_msgid: 7,
            gm_thrid: 1,
            imap_uid: 1,
            message_id_header: String::new(),
            in_reply_to: None,
            references_header: None,
            from_addr: "me@x.com".into(),
            from_name: "Me".into(),
            to_addrs: Vec::new(),
            cc_addrs: Vec::new(),
            subject: "Hi".into(),
            body_text: "x".into(),
            body_html_clean: None,
            labels: Vec::new(),
            is_read: true,
            has_attachments: false,
            has_ics: false,
            received_at: 0,
        };
        let t = row(1, "S", "", 0);
        let me = ["me@x.com".to_string()];
        let forged = thread_view(
            &t,
            std::slice::from_ref(&m),
            "me@x.com",
            &[],
            false,
            &me,
            &[],
            &HashMap::new(),
            &[],
        )
        .into_string();
        assert!(
            forged.contains("Claims to be you") && !forged.contains("sender-me"),
            "{forged}"
        );
        let real = thread_view(
            &t,
            &[m],
            "me@x.com",
            &[],
            false,
            &me,
            &[7],
            &HashMap::new(),
            &[],
        )
        .into_string();
        assert!(
            real.contains("sender-me") && !real.contains("Claims to be you"),
            "{real}"
        );
    }

    #[test]
    fn badge_counts_thread_messages_ring_shows_sender_activity() {
        let mut m = meta("Dana", "dana@x.com");
        m.messages = 4;
        m.sender_count = 25;
        let h = thread_list(Container::NeedsAnswer, &[(row(1, "S", "", 0), m)], 1).into_string();
        assert!(
            h.contains(r#"<span class="av-n" title="4 messages">4</span>"#),
            "{h}"
        );
        assert!(
            h.contains("act-hi") && h.contains("25 emails from this sender"),
            "{h}"
        );
        let mut m = meta("Eve", "eve@x.com");
        m.sender_count = 7;
        let h = thread_list(Container::NeedsAnswer, &[(row(2, "S", "", 0), m)], 1).into_string();
        assert!(!h.contains("av-n") && h.contains("act-mid"), "{h}");
        let mut m = meta("Fay", "fay@x.com");
        m.sender_count = 2;
        let h = thread_list(Container::NeedsAnswer, &[(row(3, "S", "", 0), m)], 1).into_string();
        assert!(h.contains("act-lo"), "{h}");
        let mut m = meta("Me", "me@x.com");
        m.mine = true;
        m.sender_count = 30;
        let h = thread_list(Container::NeedsAnswer, &[(row(4, "S", "", 0), m)], 1).into_string();
        assert!(!h.contains("act-"), "{h}");
    }

    #[test]
    fn stack_head_badge_sums_member_messages() {
        let g = grp("github", "github:a/b", "a/b");
        let mut m1 = meta("Dana", "notifications@github.com");
        m1.group = g.clone();
        m1.messages = 3;
        let mut m2 = meta("Eve", "notifications@github.com");
        m2.group = g;
        m2.messages = 2;
        let rows = vec![
            (row(1, "[a/b] A (PR #1)", "", 0), m1),
            (row(2, "[a/b] B (PR #2)", "", 0), m2),
        ];
        let h = thread_list(Container::NeedsAnswer, &rows, 2).into_string();
        assert!(h.contains(r#"title="5 messages">5</span>"#), "{h}");
    }

    #[test]
    fn list_renders_rows_and_stacks() {
        let gh = "notifications@github.com";
        let g = grp("github", "github:a/b", "a/b");
        let mut m1 = meta("Dana", gh);
        m1.group = g.clone();
        m1.needs_action = true;
        m1.labels = vec!["Work".into(), "OSS".into(), "Later".into()];
        let mut m2 = meta("Eve", gh);
        m2.group = g;
        let rows = vec![
            (
                row(1, "[a/b] Fix (PR #1)", "Dana requested your review", 1),
                m1,
            ),
            (row(2, "[a/b] Other (PR #2)", "merged", 0), m2),
            (
                row(3, "Hello", "hi there", 1),
                meta("Maya Chen", "maya@x.com"),
            ),
        ];
        let h = thread_list(Container::NeedsAnswer, &rows, 3).into_string();
        assert!(
            h.contains(r#"<li class="stack" id="s-github:a/b" data-stack="github:a/b" data-source="github" data-container="needs-answer" role="none">"#),
            "{h}"
        );
        assert!(h.contains("thread-row stack-head unread needs"), "{h}");
        assert!(!h.contains("row-actions"), "{h}");
        assert!(h.contains("1 need you") && h.contains("1 new"), "{h}");
        assert!(
            h.contains(r#"<span class="sender"><span class="sender-name">GitHub <span class="sep">·</span> a/b</span><span class="stack-n" title="Conversations in stack">2</span></span>"#),
            "{h}"
        );
        assert!(h.contains(r#"" class="needs""#), "{h}");
        assert!(h.contains(r#"class="thread-row unread needs dev""#), "{h}");
        assert!(h.contains(r#"data-needs="1""#), "{h}");
        assert!(
            h.contains("data-labels=\"[&quot;Work&quot;,&quot;OSS&quot;,&quot;Later&quot;]\""),
            "{h}"
        );
        assert!(
            h.contains(r#"<span class="chip chip-label tinted" style="--h:"#)
                && h.contains(r#"<span class="chip chip-label">+1</span>"#),
            "{h}"
        );
        assert!(h.contains(r#"<span class="ref">#1</span>"#), "{h}");
        assert!(
            h.contains("chip chip-needs") && h.contains("Review requested"),
            "{h}"
        );
        assert!(h.contains(r#"data-status="merged""#), "{h}");
        assert!(
            h.contains(r#"<span class="sender">Maya Chen</span>"#),
            "{h}"
        );
        assert!(
            h.contains(r#"class="avatar""#) && !h.contains(r#"data-act="done""#),
            "{h}"
        );
        assert!(
            h.contains(r#"<a class="line" href="/threads/3" tabindex="-1">"#),
            "{h}"
        );
        assert!(!h.contains("hx-get=\"/threads/"), "{h}");
    }

    #[test]
    fn stack_labels_and_plain_rows() {
        let npm = Group {
            kind: "npm".into(),
            key: "npm:left-pad".into(),
            title: "npm · left-pad".into(),
        };
        let h = stack_label(&npm).into_string();
        assert_eq!(h, r#"npm <span class="sep">·</span> left-pad"#);
        let bare = Group {
            kind: "crates".into(),
            key: "crates".into(),
            title: "crates.io".into(),
        };
        assert_eq!(stack_label(&bare).into_string(), "crates.io");
        let bulk = Group {
            kind: "bulk".into(),
            key: "domain:x.y".into(),
            title: "x.y".into(),
        };
        assert_eq!(stack_label(&bulk).into_string(), "x.y");
        // Same sender without a backend group never stacks; flagged rows without a
        // dev parse say "Needs you".
        let mut m = meta("Ann", "ann@x.com");
        m.needs_action = true;
        let rows = vec![(row(1, "A", "a", 0), m.clone()), (row(2, "B", "b", 0), m)];
        let h = thread_list(Container::NeedsAnswer, &rows, 2).into_string();
        assert!(
            !h.contains("class=\"stack\"") && h.contains("Needs you"),
            "{h}"
        );
        let v = needs_action_list(&rows).into_string();
        assert!(v.contains(r#"<ul class="threads" id="threads" role="listbox" aria-label="Needs you" tabindex="0" data-container="">"#), "{v}");
        assert!(!needs_action_list(&[]).into_string().contains("<li"));
    }

    #[test]
    fn preview_truncates_and_is_char_safe() {
        let mut m = MessageRow {
            id: 1,
            gm_msgid: 1,
            gm_thrid: 1,
            imap_uid: 1,
            message_id_header: String::new(),
            in_reply_to: None,
            references_header: None,
            from_addr: "a@x.com".into(),
            from_name: "Ann".into(),
            to_addrs: Vec::new(),
            cc_addrs: Vec::new(),
            subject: "S".into(),
            body_text: "é".repeat(2500),
            body_html_clean: None,
            labels: Vec::new(),
            is_read: true,
            has_attachments: false,
            has_ics: false,
            received_at: 0,
        };
        let t = row(1, "S", "", 0);
        let h = thread_preview(&t, &[m.clone()]).into_string();
        assert!(
            h.contains(&"é".repeat(2000)) && !h.contains(&"é".repeat(2001)),
            "len"
        );
        assert!(h.contains("…") && h.contains("<kbd>v</kbd>"));
        m.body_text = "short".into();
        assert!(!thread_preview(&t, &[m]).into_string().contains('…'));
    }

    fn fixture_msg(html: Option<&str>) -> MessageRow {
        MessageRow {
            id: 1,
            gm_msgid: 1,
            gm_thrid: 1,
            imap_uid: 1,
            message_id_header: String::new(),
            in_reply_to: None,
            references_header: None,
            from_addr: "a@x.com".into(),
            from_name: "Ann".into(),
            to_addrs: Vec::new(),
            cc_addrs: Vec::new(),
            subject: "S".into(),
            body_text: "plain".into(),
            body_html_clean: html.map(Into::into),
            labels: Vec::new(),
            is_read: true,
            has_attachments: false,
            has_ics: false,
            received_at: 0,
        }
    }

    #[test]
    fn thread_view_keeps_header_and_toolbar_outside_the_scrolling_body() {
        let m = fixture_msg(Some("<p>hi</p>"));
        let h = thread_view(
            &row(1, "S", "", 0),
            &[m],
            "me@x.com",
            &[],
            false,
            &[],
            &[],
            &HashMap::new(),
            &[],
        )
        .into_string();
        let body = h.find(r#"class="thread-body""#).expect("scroll body");
        assert!(h.find("pane-head").unwrap() < body, "{h}");
        assert!(h.find(r#"class="toolbar""#).unwrap() < body, "{h}");
        for later in ["class=\"messages\"", "ai-slot", "state-slot", "invites"] {
            assert!(h.find(later).unwrap() > body, "{later}: {h}");
        }
    }

    #[test]
    fn preview_keeps_head_and_foot_outside_the_scrolling_body() {
        let m = fixture_msg(Some("<p>hi</p>"));
        let h = thread_preview(&row(1, "S", "", 0), &[m]).into_string();
        let sc = h.find(r#"class="preview-scroll""#).expect("scroll body");
        assert!(h.find("preview-head").unwrap() < sc, "{h}");
        assert!(h.find("<iframe").unwrap() > sc, "{h}");
        assert!(
            h.find("preview-foot").unwrap() > h.find("</iframe>").unwrap(),
            "{h}"
        );
    }

    #[test]
    fn blank_html_bodies_get_no_frame() {
        assert!(blank_html("<html><body><div><br></div>\n</body></html>"));
        assert!(blank_html("<div>&nbsp;</div>"));
        assert!(!blank_html("<div>Hallo</div>"));
        assert!(!blank_html("<img src=\"cid:a\">"));
    }

    #[test]
    fn frames_stay_script_free_but_same_origin_for_auto_height() {
        let h = message_frame("A", "a@x.com", "<p>x</p>", false, 1).into_string();
        assert!(
            h.contains("allow-same-origin") && !h.contains("allow-scripts"),
            "{h}"
        );
    }

    #[test]
    fn preview_renders_sandboxed_html_with_banner() {
        let m = MessageRow {
            id: 1,
            gm_msgid: 1,
            gm_thrid: 1,
            imap_uid: 1,
            message_id_header: String::new(),
            in_reply_to: None,
            references_header: None,
            from_addr: "a@x.com".into(),
            from_name: "Ann".into(),
            to_addrs: Vec::new(),
            cc_addrs: Vec::new(),
            subject: "S".into(),
            body_text: "plain".into(),
            body_html_clean: Some(r#"<p>hi</p><img src="https://t.x/p.gif">"#.into()),
            labels: Vec::new(),
            is_read: true,
            has_attachments: false,
            has_ics: false,
            received_at: 0,
        };
        let h = thread_preview(&row(1, "S", "", 0), &[m]).into_string();
        assert!(h.contains("<iframe sandbox="), "{h}");
        assert!(
            h.contains("data-src=&quot;https://t.x/p.gif")
                || h.contains("data-src=\"https://t.x/p.gif"),
            "{h}"
        );
        assert!(
            h.contains("load-images")
                && h.contains("Load remote images")
                && h.contains("data-sender=\"a@x.com\""),
            "{h}"
        );
        assert!(h.contains("data-compact"));
    }

    #[test]
    fn thread_toolbar_offers_load_images_only_when_blocked() {
        let mk = |html: &str| MessageRow {
            id: 1,
            gm_msgid: 1,
            gm_thrid: 1,
            imap_uid: 1,
            message_id_header: String::new(),
            in_reply_to: None,
            references_header: None,
            from_addr: "a@x.com".into(),
            from_name: "Ann".into(),
            to_addrs: Vec::new(),
            cc_addrs: Vec::new(),
            subject: "S".into(),
            body_text: "plain".into(),
            body_html_clean: Some(html.into()),
            labels: Vec::new(),
            is_read: true,
            has_attachments: false,
            has_ics: false,
            received_at: 0,
        };
        let t = row(1, "S", "", 0);
        let view = |m: MessageRow| {
            thread_view(
                &t,
                &[m],
                "me@x.com",
                &[],
                false,
                &[],
                &[],
                &HashMap::new(),
                &[],
            )
            .into_string()
        };
        let with = view(mk(r#"<p>hi</p><img src="https://t.x/p.gif">"#));
        assert!(
            with.contains(r#"data-act="load-images""#) && with.contains("Images"),
            "{with}"
        );
        // One row: primary group, divider, secondary group, then More right after it.
        let main = with.find(r#"class="tb-main""#).expect("primary group");
        let sep = with.find(r#"class="tb-sep""#).expect("divider");
        let extra = with.find(r#"class="tb-extra""#).expect("secondary group");
        let more = with.find("data-palette").expect("More");
        assert!(main < sep && sep < extra && extra < more, "{with}");
        let sec = &with[extra..more];
        for act in [
            r#"data-act="kaihuman""#,
            r#"data-act="export-github""#,
            r#"data-act="load-images""#,
        ] {
            assert!(sec.contains(act), "{act} not secondary: {sec}");
        }
        assert!(with[main..sep].contains(r#"data-act="trash""#), "{with}");
        // Stored (ingest-sanitized) form: src already moved to data-src.
        let stored = view(mk(
            r#"<p>hi</p><img src="data:image/gif;base64,AAA" data-src="https://t.x/p.gif">"#,
        ));
        assert!(stored.contains(r#"data-act="load-images""#), "{stored}");
        assert!(stored.contains("img-banner"), "{stored}");
        let without = view(mk("<p>hi</p>"));
        assert!(!without.contains(r#"data-act="load-images""#), "{without}");
    }

    #[test]
    fn message_doc_has_csp_meta() {
        let d = message_doc("<p>x</p>", 1);
        assert!(
            d.contains(r#"http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data: 'self'; style-src 'unsafe-inline'""#),
            "{d}"
        );
        assert!(d.find("Content-Security-Policy") < d.find("<p>x</p>"));
    }

    #[test]
    fn message_doc_rewrites_cid_images_without_blocking_them() {
        let h = r#"<p>a</p><img src="cid:logo 1@x"><img src="data:x" data-src="https://cdn.example/a.png">"#;
        let d = message_doc(h, 42);
        assert!(d.contains(r#"src="/messages/42/cid/logo%201%40x""#), "{d}");
        assert!(!d.contains("cid:"), "{d}");
        assert!(!has_blocked_images(r#"<img src="cid:logo">"#));
        assert!(trackers::find(r#"<img src="cid:logo" width="1" height="1">"#).is_empty());
    }

    #[test]
    fn message_doc_keeps_table_columns_readable() {
        let d = message_doc("<table><tr><th>Status</th></tr></table>", 1);
        assert!(!d.contains("overflow-wrap:anywhere"), "{d}");
        assert!(
            d.contains("word-break:normal") && d.contains("overflow-wrap:break-word"),
            "{d}"
        );
    }

    #[test]
    fn images_blocked() {
        let s = block_remote_images(r#"<img src="https://t.x/p.gif"><img src="cid:1">"#);
        assert!(s.contains(r#"data-src="https://t.x/p.gif""#));
        assert!(s.contains(r#" src="cid:1""#));
    }

    #[test]
    fn plain_text_not_framed() {
        let t = ThreadRow {
            gm_thrid: 1,
            subject: "Hi".into(),
            snippet: String::new(),
            last_message_at: 0,
            unread_count: 0,
            container: "done".into(),
            kaihuman_ref: None,
            suggest_feed: false,
        };
        let m = MessageRow {
            id: 1,
            gm_msgid: 1,
            gm_thrid: 1,
            imap_uid: 1,
            message_id_header: String::new(),
            in_reply_to: None,
            references_header: None,
            from_addr: "a@x.com".into(),
            from_name: String::new(),
            to_addrs: Vec::new(),
            cc_addrs: Vec::new(),
            subject: "Hi".into(),
            body_text: "<b>x</b>".into(),
            body_html_clean: None,
            labels: Vec::new(),
            is_read: true,
            has_attachments: false,
            has_ics: false,
            received_at: 0,
        };
        let v = thread_view(
            &t,
            &[m],
            "me@x.com",
            &[],
            false,
            &[],
            &[],
            &HashMap::new(),
            &[],
        )
        .into_string();
        assert!(
            v.contains("&lt;b&gt;x&lt;/b&gt;") && !v.contains("<iframe"),
            "{v}"
        );
    }

    #[test]
    fn sidebar_links_security_with_its_go_key() {
        let s = sidebar(&[], None, 0, &[], None, (0, 0), &Default::default(), 0, 0).into_string();
        assert!(
            s.contains(r#"<a class="side-link security-link" href="/security""#),
            "{s}"
        );
        assert!(s.contains("(g ,)") && s.contains(">Security</span>"), "{s}");
    }
}
