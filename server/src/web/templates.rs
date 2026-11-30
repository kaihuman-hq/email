//! maud templates: app shell, login, and HTMX fragments.

use maud::{DOCTYPE, Markup, PreEscaped, html};

use crate::config::Identity;
use crate::db::Container;
use crate::db::rules::SenderRule;
use crate::db::threads::{MessageRow, ScreenerRow, SearchHit, ThreadRow};

fn head(title: &str) -> Markup {
    html! {
        meta charset="utf-8";
        meta name="viewport" content="width=device-width, initial-scale=1";
        meta name="color-scheme" content="light dark";
        title { (title) }
        link rel="stylesheet" href="/assets/app.css";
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
                    aside #sidebar hx-get="/sidebar" hx-trigger="load, mail-changed from:body" {}
                    section #list hx-get="/containers/needs-answer" hx-trigger="load" {}
                    main #pane {}
                }
                div #toast-root {}
                div #palette-root {}
                script type="module" src="/assets/app.js" {}
            }
        }
    }
}

pub fn login(error: Option<&str>) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head { (head("Sign in")) }
            body.login {
                form.login-card method="post" action="/login" {
                    div.brand { span.brand-mark { "m" } "mail" }
                    p.muted { "Enter your access token to continue." }
                    @if let Some(e) = error { p.error role="alert" { (e) } }
                    label.field {
                        span { "Token" }
                        input type="password" name="token" autocomplete="current-password" autofocus required;
                    }
                    button.btn.btn-primary type="submit" { "Sign in" }
                }
            }
        }
    }
}

pub fn label(c: Container) -> &'static str {
    match c {
        Container::Screener => "Screener",
        Container::NeedsAnswer => "Needs answer",
        Container::Waiting => "Waiting",
        Container::Feed => "Feed",
        Container::PaperTrail => "Paper trail",
        Container::Done => "Done",
    }
}

/// One-line purpose of a container (list header).
fn blurb(c: Container) -> &'static str {
    match c {
        Container::Screener => "First-time senders wait here until you decide.",
        Container::NeedsAnswer => "Conversations waiting on you.",
        Container::Waiting => "Replies you're waiting on from others.",
        Container::Feed => "Newsletters and updates to read at leisure.",
        Container::PaperTrail => "Receipts, tickets and confirmations.",
        Container::Done => "Finished conversations.",
    }
}

/// Empty-state title and guidance.
fn empty_copy(c: Container) -> (&'static str, &'static str) {
    match c {
        Container::Screener => (
            "No new senders",
            "When someone writes for the first time, you'll decide here whether they get in.",
        ),
        Container::NeedsAnswer => (
            "You're all caught up",
            "Nothing needs an answer right now. Press c to write something new.",
        ),
        Container::Waiting => (
            "Nothing pending",
            "Press w on a conversation to park it here until they reply.",
        ),
        Container::Feed => (
            "Your feed is quiet",
            "Newsletters you allow in from the Screener land here.",
        ),
        Container::PaperTrail => (
            "No receipts yet",
            "Send order confirmations and tickets here from the Screener.",
        ),
        Container::Done => (
            "Nothing done yet",
            "Press e on a conversation to mark it done and clear it away.",
        ),
    }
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
        "waiting" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#,
        "feed" => {
            r#"<path d="M4 5h13v14H6a2 2 0 0 1-2-2z"/><path d="M17 9h3v8a2 2 0 0 1-2 2"/><path d="M8 9h5M8 13h5"/>"#
        }
        "paper-trail" => r#"<path d="M6 3h12v18l-3-2-3 2-3-2-3 2z"/><path d="M9 8h6M9 12h6"/>"#,
        "done" => r#"<circle cx="12" cy="12" r="9"/><path d="M8 12l3 3 5-6"/>"#,
        "compose" => r#"<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="M14 6l4 4"/>"#,
        "rules" => {
            r#"<path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>"#
        }
        "search" => r#"<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>"#,
        "clip" => {
            r#"<path d="M20 11l-8.5 8.5a5 5 0 0 1-7-7L13 4a3.5 3.5 0 0 1 5 5l-8.5 8.5a2 2 0 0 1-3-3L14 7"/>"#
        }
        "out" => r#"<path d="M7 17L17 7M9 7h8v8"/>"#,
        "back" => r#"<path d="M15 18l-6-6 6-6"/>"#,
        "moon" => r#"<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"/>"#,
        "image" => {
            r#"<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="9" cy="10" r="2"/><path d="M21 17l-5-5-9 7"/>"#
        }
        "block" => r#"<circle cx="12" cy="12" r="9"/><path d="M6 6l12 12"/>"#,
        "check" => r#"<path d="M5 12l5 5 9-10"/>"#,
        "send" => r#"<path d="M4 12l16-8-6 16-3-7z"/>"#,
        "command" => {
            r#"<path d="M9 6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3z"/>"#
        }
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

pub fn sidebar(counts: &[SidebarCount], active: Option<Container>) -> Markup {
    html! {
        nav.containers aria-label="Containers" {
            @for s in counts {
                @let c = s.container;
                a.container-link href={"#" (c.as_str())} data-container=(c.as_str())
                    aria-current=[(active == Some(c)).then_some("true")]
                    title=(label(c))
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
        div.sidebar-foot {
            button.btn.btn-primary.compose-link type="button" hx-get="/compose" hx-target="#pane" title="Compose (c)" {
                (icon("compose")) span.label { "Compose" } kbd { "c" }
            }
            a.side-link.rules-link href="#rules" hx-get="/rules" hx-target="#pane" title="Sender rules" {
                (icon("rules")) span.label { "Sender rules" }
            }
            button.side-link type="button" data-theme-toggle title="Toggle light/dark" {
                (icon("moon")) span.label { "Theme" }
            }
        }
    }
}

/// Civil date (UTC) for a day count since the epoch (Howard Hinnant).
fn civil(days: i64) -> (i64, i64, i64) {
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
fn iso(ts: i64) -> String {
    format!("{}Z", fmt_time(ts).replacen(' ', "T", 1))
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];

/// Compact list date relative to `now` (UTC; the client re-renders it in local time):
/// `14:05` today, `Yesterday`, weekday within a week, `Nov 3` this year, else `Mar 2, 2024`.
pub fn rel_time(ts: i64, now: i64) -> String {
    let (day, today) = (ts.div_euclid(86_400), now.div_euclid(86_400));
    let (y, m, d) = civil(day);
    let secs = ts.rem_euclid(86_400);
    let mon = MONTHS[(m - 1).clamp(0, 11) as usize];
    match today - day {
        0 => format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60),
        1 => "Yesterday".into(),
        2..=6 => WEEKDAYS[day.rem_euclid(7) as usize].into(),
        _ if civil(today).0 == y => format!("{mon} {d}"),
        _ => format!("{mon} {d}, {y}"),
    }
}

fn time_el(ts: i64, now: i64) -> Markup {
    html! { time datetime=(iso(ts)) data-ts=(ts) title=(fmt_time(ts)) { (rel_time(ts, now)) } }
}

/// Stable hue for an avatar from an address.
fn hue(s: &str) -> u32 {
    s.bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)))
        % 360
}

fn initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

fn avatar(name: &str, addr: &str) -> Markup {
    html! { span.avatar style={"--h:" (hue(addr))} aria-hidden="true" { (initial(name)) } }
}

fn display_name<'a>(name: &'a str, addr: &'a str) -> &'a str {
    if name.trim().is_empty() { addr } else { name }
}

/// Per-row extras the list query does not carry.
#[derive(Debug, Clone, Default)]
pub struct RowMeta {
    pub from_name: String,
    pub from_addr: String,
    pub messages: i64,
    pub attachments: bool,
}

fn row_link(t: &ThreadRow, m: &RowMeta, excerpt: Option<&str>, now: i64) -> Markup {
    let who = display_name(&m.from_name, &m.from_addr);
    html! {
        a.thread-row.unread[t.unread_count > 0] href={"/threads/" (t.gm_thrid)} data-thrid=(t.gm_thrid)
            hx-get={"/threads/" (t.gm_thrid)} hx-target="#pane" hx-push-url="false" {
            (avatar(who, &m.from_addr))
            span.row-main {
                span.row-top {
                    span.sender { (who) }
                    @if m.messages > 1 { span.msg-count title="Messages in thread" { (m.messages) } }
                    @if m.attachments { span.clip title="Has attachments" { (icon("clip")) } }
                    (time_el(t.last_message_at, now))
                }
                span.subject {
                    @if t.unread_count > 0 { span.dot {} span.sr-only { "Unread: " } }
                    (if t.subject.trim().is_empty() { "(no subject)" } else { &t.subject })
                }
                span.snippet { (excerpt.unwrap_or(&t.snippet)) }
            }
        }
    }
}

fn list_head(title: &str, sub: &str, n: i64) -> Markup {
    html! {
        header.list-head {
            div {
                h2 { (title) @if n > 0 { " " span.list-n { (n) } } }
                p.muted { (sub) }
            }
        }
    }
}

fn empty_state(icon_name: &str, title: &str, body: &str) -> Markup {
    html! {
        div.empty {
            span.empty-icon { (icon(icon_name)) }
            p.empty-title { (title) }
            p.muted { (body) }
        }
    }
}

const ALLOW_TARGETS: [Container; 3] = [
    Container::NeedsAnswer,
    Container::Feed,
    Container::PaperTrail,
];

fn target_select(suggest_feed: bool) -> Markup {
    let pick = if suggest_feed {
        Container::Feed
    } else {
        Container::NeedsAnswer
    };
    html! {
        select name="target" aria-label="Allow into" {
            @for c in ALLOW_TARGETS {
                option value=(c.as_str()) selected[c == pick] { (label(c)) }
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

fn screener_row(r: &ScreenerRow, now: i64) -> Markup {
    let t = &r.thread;
    let who = display_name(&r.from_name, &r.from_addr);
    let meta = RowMeta {
        from_name: r.from_name.clone(),
        from_addr: r.from_addr.clone(),
        ..RowMeta::default()
    };
    html! {
        li.screener-row {
            div.screener-who {
                input.pick type="checkbox" name="gm_thrid" value=(t.gm_thrid) form="screener-bulk"
                    aria-label={"Select " (who) " for bulk decision"};
                (avatar(who, &r.from_addr))
                div.who {
                    strong { (who) }
                    span.addr { (r.from_addr) }
                }
                @if t.suggest_feed {
                    span.hint title="Has a List-Unsubscribe header" { "Looks like a newsletter: suggest Feed" }
                }
            }
            (row_link(t, &meta, None, now))
            form.decide hx-post="/screener/decide" hx-swap="none" {
                input type="hidden" name="gm_thrid" value=(t.gm_thrid);
                span.decide-label { "Allow into" }
                (target_select(t.suggest_feed))
                (scope_select())
                (decide_buttons())
            }
        }
    }
}

/// Screener: per-sender decisions plus a bulk form over checked rows.
pub fn screener_list(rows: &[ScreenerRow], total: i64) -> Markup {
    let now = crate::db::now_unix();
    html! {
        (list_head(label(Container::Screener), blurb(Container::Screener), total))
        @if rows.is_empty() {
            @let (t, b) = empty_copy(Container::Screener);
            (empty_state("screener", t, b))
        } @else {
            form #screener-bulk.decide.bulk hx-post="/screener/decide" hx-swap="none" {
                span.decide-label { "Selected (x):" }
                (target_select(false))
                (scope_select())
                (decide_buttons())
            }
        }
        ul #threads.screener data-container="screener" {
            @for r in rows { (screener_row(r, now)) }
        }
    }
}

pub fn thread_list(c: Container, rows: &[(ThreadRow, RowMeta)], total: i64) -> Markup {
    let now = crate::db::now_unix();
    html! {
        (list_head(label(c), blurb(c), total))
        @if rows.is_empty() {
            @let (t, b) = empty_copy(c);
            (empty_state(c.as_str(), t, b))
        }
        ul #threads data-container=(c.as_str()) {
            @for (t, m) in rows { li { (row_link(t, m, None, now)) } }
        }
    }
}

/// Sender rules management (list + delete).
pub fn rules_view(rules: &[SenderRule]) -> Markup {
    html! {
        section #rules.pane-page {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Sender rules" }
                    p.muted { "Decisions from the Screener. Delete a rule to screen that sender again." }
                }
            }
            @if rules.is_empty() {
                (empty_state("rules", "No rules yet", "Allow or block senders in the Screener and they'll show up here."))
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

pub fn search_results(q: &str, hits: &[(SearchHit, RowMeta)], gmail_note: bool) -> Markup {
    let now = crate::db::now_unix();
    html! {
        header.list-head {
            div {
                h2 { "Results" @if !hits.is_empty() { " " span.list-n { (hits.len()) } } }
                p.muted { "for “" (q) "”" }
            }
        }
        @if gmail_note {
            (empty_state("search", "Gmail search is not available yet", "Only mail synced to this client can be searched for now."))
        }
        @if hits.is_empty() && !gmail_note {
            (empty_state("search", "No local results", "Try fewer or different words, or search Gmail instead."))
        }
        ul #threads {
            @for (h, m) in hits { li { (row_link(&h.thread, m, Some(&h.excerpt), now)) } }
        }
        @if !q.is_empty() && !gmail_note {
            div.list-foot {
                button.btn.btn-ghost.gmail-search hx-get="/search" hx-vals=(serde_json::json!({"q": q, "gmail": "1"}).to_string())
                    hx-target="#list" { (icon("search")) "Search Gmail instead" }
            }
        }
    }
}

/// Block remote images: `src="http…"` → `data-src="http…"` (restored by the toggle).
pub fn block_remote_images(html_in: &str) -> String {
    html_in
        .replace(" src=\"http", " data-src=\"http")
        .replace(" src=\"//", " data-src=\"//")
}

fn message_doc(h: &str) -> String {
    format!(
        "<!doctype html><meta charset=utf-8><base target=_blank>\
         <style>body{{font:15px/1.6 system-ui,-apple-system,'Segoe UI',sans-serif;margin:16px 20px;color:#1d1f23;background:#fff;overflow-wrap:anywhere}}\
         img{{max-width:100%;height:auto}}a{{color:#0b6b57}}</style>{}",
        block_remote_images(h)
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

fn back_button() -> Markup {
    html! {
        button.btn.btn-ghost.btn-icon.back type="button" data-back aria-label="Back to list" { (icon("back")) }
    }
}

fn tool(icon_name: &str, text: &str, key: &str) -> Markup {
    html! { (icon(icon_name)) span.label { (text) } kbd aria-hidden="true" { (key) } }
}

pub fn thread_view(
    t: &ThreadRow,
    messages: &[MessageRow],
    reply_from: &str,
    kaihuman_url: &str,
) -> Markup {
    let now = crate::db::now_unix();
    let cont = t.container.parse::<Container>().ok();
    let last = messages.len().saturating_sub(1);
    html! {
        article.thread data-thrid=(t.gm_thrid) data-container=(t.container) data-from=(reply_from) {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { (if t.subject.trim().is_empty() { "(no subject)" } else { &t.subject }) }
                    p.muted {
                        @if let Some(c) = cont { span.chip { (icon(c.as_str())) (label(c)) } }
                        span { (messages.len()) @if messages.len() == 1 { " message" } @else { " messages" } }
                        span #kaihuman-badge {
                            @if let Some(r) = &t.kaihuman_ref { (kaihuman_badge(r, kaihuman_url)) }
                        }
                    }
                }
            }
            div.toolbar role="toolbar" aria-label="Thread actions" {
                button.btn.btn-primary data-action="reply" hx-get={"/compose?thread=" (t.gm_thrid)} hx-target="#pane" title="Reply (r)" {
                    (tool("reply", "Reply", "r"))
                }
                button.btn data-action="archive" hx-post={"/threads/" (t.gm_thrid) "/container"}
                    hx-vals=r#"{"container":"done"}"# hx-target="#pane" title="Mark done (e)" {
                    (tool("done", "Done", "e"))
                }
                button.btn data-action="waiting" hx-post={"/threads/" (t.gm_thrid) "/container"}
                    hx-vals=r#"{"container":"waiting"}"# hx-target="#pane" title="Move to Waiting (w)" {
                    (tool("waiting", "Waiting", "w"))
                }
                button.btn data-action="promote" hx-post={"/threads/" (t.gm_thrid) "/kaihuman"}
                    hx-target="#kaihuman-badge" title="Send to kaihuman (p)" {
                    (tool("out", "To kaihuman", "p"))
                }
                button.btn.btn-ghost.more type="button" data-palette title="More actions (Ctrl/Cmd+K)" {
                    (icon("command")) span.label { "More" }
                }
            }
            ol.messages {
                @for (i, m) in messages.iter().enumerate() {
                    @let who = display_name(&m.from_name, &m.from_addr);
                    li.message.latest[i == last] {
                        div.meta {
                            (avatar(who, &m.from_addr))
                            div.who {
                                strong { (who) }
                                span.addr { (m.from_addr) }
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
                        @match m.body_html_clean.as_deref() {
                            Some(h) if !h.trim().is_empty() => {
                                @let (chars, blocks, rich) = frame_hints(h);
                                iframe sandbox="allow-popups allow-popups-to-escape-sandbox"
                                    title={"Message from " (who)}
                                    data-chars=(chars) data-blocks=(blocks) data-rich=(u8::from(rich))
                                    srcdoc=(message_doc(h)) {}
                                @if h.contains(" data-src=\"") || block_remote_images(h) != h {
                                    button.btn.btn-ghost.btn-sm.load-images type="button" { (icon("image")) "Load remote images" }
                                }
                            }
                            _ => { div.body-text { (m.body_text) } }
                        }
                    }
                }
            }
        }
    }
}

/// Badge for a promoted thread. Links to `url_template` (`{id}` replaced) when
/// set, else to the reference itself when it is already a URL.
pub fn kaihuman_badge(reference: &str, url_template: &str) -> Markup {
    let href = if !url_template.is_empty() {
        Some(url_template.replace("{id}", &url_escape(reference)))
    } else if reference.starts_with("https://") || reference.starts_with("http://") {
        Some(reference.to_string())
    } else {
        None
    };
    html! {
        span.badge {
            "kaihuman: "
            @if let Some(h) = href {
                a href=(h) target="_blank" rel="noopener noreferrer" { (reference) }
            } @else { (reference) }
        }
    }
}

pub struct ComposeInit<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub subject: &'a str,
    pub thread: Option<i64>,
}

pub fn compose(identities: &[Identity], init: &ComposeInit<'_>) -> Markup {
    let title = if init.thread.is_some() {
        "Reply"
    } else {
        "New message"
    };
    html! {
        form #compose.pane-page hx-post="/send" hx-target="#toast-root" hx-swap="innerHTML" {
            header.pane-head {
                (back_button())
                div.pane-title { h1 { (title) } }
            }
            div.sheet {
                @if let Some(t) = init.thread { input type="hidden" name="thread" value=(t); }
                label.row { span { "From" }
                    select name="from" {
                        @for i in identities {
                            option value=(i.email) selected[i.email.eq_ignore_ascii_case(init.from)] {
                                (i.name) " <" (i.email) ">"
                            }
                        }
                    }
                }
                label.row { span { "To" } input name="to" type="text" value=(init.to) autocomplete="off" required; }
                label.row { span { "Cc" } input name="cc" type="text" autocomplete="off"; }
                label.row { span { "Subject" } input name="subject" type="text" value=(init.subject); }
                textarea name="body" rows="14" placeholder="Write your message. Markdown works." aria-label="Message" data-island="composer" {}
                footer.sheet-foot {
                    button.btn.btn-primary type="submit" { (icon("send")) "Send" }
                    span.muted.small { kbd { "Ctrl/⌘ ↵" } " send · " kbd { "Esc" } " discard · undo for a few seconds after sending" }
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
    fn time_format() {
        assert_eq!(fmt_time(0), "1970-01-01 00:00");
        assert_eq!(fmt_time(1_700_000_000), "2023-11-14 22:13");
    }

    #[test]
    fn relative_time() {
        let now = 1_700_000_000; // Tue 2023-11-14 22:13 UTC
        assert_eq!(rel_time(now - 60, now), "22:12");
        assert_eq!(rel_time(now - 86_400, now), "Yesterday");
        assert_eq!(rel_time(now - 3 * 86_400, now), "Sat");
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
        let v = thread_view(&t, &[m], "me@x.com", "").into_string();
        assert!(
            v.contains("&lt;b&gt;x&lt;/b&gt;") && !v.contains("<iframe"),
            "{v}"
        );
    }
}
