//! maud templates: app shell, login, and HTMX fragments.

use maud::{DOCTYPE, Markup, html};

use crate::config::Identity;
use crate::db::Container;
use crate::db::rules::SenderRule;
use crate::db::threads::{MessageRow, ScreenerRow, SearchHit, ThreadRow};

fn head(title: &str) -> Markup {
    html! {
        meta charset="utf-8";
        meta name="viewport" content="width=device-width, initial-scale=1";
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

/// Point a shell (embedded `index.html` or [`shell`]) at a deep-linked thread:
/// list shows its container, pane loads the thread.
pub fn deep_link_shell(index_html: &str, c: Container, gm_thrid: i64) -> String {
    index_html
        .replacen(
            "hx-get=\"/containers/needs-answer\"",
            &format!("hx-get=\"/containers/{}\"", c.as_str()),
            1,
        )
        .replacen(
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
                aside #sidebar hx-get="/sidebar" hx-trigger="load, mail-changed from:body" {}
                section #list hx-get="/containers/needs-answer" hx-trigger="load" {}
                main #pane {}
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
                form method="post" action="/login" {
                    h1 { "mail" }
                    @if let Some(e) = error { p.error { (e) } }
                    input type="password" name="token" placeholder="token" autofocus required;
                    button type="submit" { "Sign in" }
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

pub fn sidebar(counts: &[(Container, i64)], active: Option<Container>) -> Markup {
    html! {
        nav {
            @for (c, n) in counts {
                a.container-link data-container=(c.as_str())
                    aria-current=[(active == Some(*c)).then_some("true")]
                    hx-get={"/containers/" (c.as_str())} hx-target="#list" hx-push-url="false" {
                    (label(*c))
                    @if *n > 0 { " " span.count { (n) } }
                }
            }
            a.compose-link hx-get="/compose" hx-target="#pane" { "Compose" }
            a.rules-link hx-get="/rules" hx-target="#pane" { "Sender rules" }
        }
    }
}

/// Unix seconds → `YYYY-MM-DD HH:MM` (UTC).
pub fn fmt_time(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60
    )
}

fn row_link(t: &ThreadRow, excerpt: Option<&str>) -> Markup {
    html! {
        a.thread-row.unread[t.unread_count > 0] data-thrid=(t.gm_thrid)
            hx-get={"/threads/" (t.gm_thrid)} hx-target="#pane" {
            span.subject { (t.subject) }
            span.snippet { (excerpt.unwrap_or(&t.snippet)) }
            time { (fmt_time(t.last_message_at)) }
        }
    }
}

fn thread_row(t: &ThreadRow, excerpt: Option<&str>) -> Markup {
    html! { li { (row_link(t, excerpt)) } }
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

fn screener_row(r: &ScreenerRow) -> Markup {
    let t = &r.thread;
    html! {
        li.screener-row {
            input.pick type="checkbox" name="gm_thrid" value=(t.gm_thrid) form="screener-bulk"
                aria-label="Select for bulk decision";
            div.sender {
                strong { (if r.from_name.is_empty() { &r.from_addr } else { &r.from_name }) }
                " <" (r.from_addr) ">"
                @if t.suggest_feed {
                    " " span.hint title="Has a List-Unsubscribe header" { "Looks like a newsletter: suggest Feed" }
                }
            }
            (row_link(t, None))
            form.decide hx-post="/screener/decide" hx-swap="none" {
                input type="hidden" name="gm_thrid" value=(t.gm_thrid);
                (target_select(t.suggest_feed))
                (scope_select())
                button name="action" value="allow" { "Allow" }
                button name="action" value="block" { "Block" }
            }
        }
    }
}

/// Screener: per-sender decisions plus a bulk form over checked rows.
pub fn screener_list(rows: &[ScreenerRow]) -> Markup {
    html! {
        h2 { (label(Container::Screener)) }
        @if rows.is_empty() { p.empty { "Nothing here." } } @else {
            form #screener-bulk.decide hx-post="/screener/decide" hx-swap="none" {
                "Selected: "
                (target_select(false))
                (scope_select())
                button name="action" value="allow" { "Allow" }
                button name="action" value="block" { "Block" }
            }
        }
        ul #threads data-container="screener" {
            @for r in rows { (screener_row(r)) }
        }
    }
}

pub fn thread_list(c: Container, threads: &[ThreadRow]) -> Markup {
    html! {
        h2 { (label(c)) }
        @if threads.is_empty() { p.empty { "Nothing here." } }
        ul #threads data-container=(c.as_str()) {
            @for t in threads { (thread_row(t, None)) }
        }
    }
}

/// Sender rules management (list + delete).
pub fn rules_view(rules: &[SenderRule]) -> Markup {
    html! {
        section #rules {
            h2 { "Sender rules" }
            @if rules.is_empty() { p.empty { "No rules yet. Decide senders in the Screener." } } @else {
                table.rules {
                    thead { tr { th { "Pattern" } th { "Action" } th { "Container" } th { "Added" } th {} } }
                    tbody {
                        @for r in rules {
                            tr {
                                td { code { (r.pattern) } }
                                td { (r.action.as_str()) }
                                td { (label(r.target_container)) }
                                td { (fmt_time(r.created_at)) }
                                td {
                                    button hx-delete={"/rules/" (url_escape(&r.pattern))}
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

pub fn search_results(q: &str, hits: &[SearchHit], gmail_note: bool) -> Markup {
    html! {
        h2 { "Search: " (q) }
        @if gmail_note { p.empty { "Gmail-side search is not available yet." } }
        @if hits.is_empty() && !gmail_note { p.empty { "No local results." } }
        ul #threads {
            @for h in hits { (thread_row(&h.thread, Some(&h.excerpt))) }
        }
        @if !q.is_empty() && !gmail_note {
            button.gmail-search hx-get="/search" hx-vals=(serde_json::json!({"q": q, "gmail": "1"}).to_string())
                hx-target="#list" { "Search Gmail instead" }
        }
    }
}

/// Block remote images: `src="http…"` → `data-src="http…"` (restored by the toggle).
pub fn block_remote_images(html_in: &str) -> String {
    html_in
        .replace(" src=\"http", " data-src=\"http")
        .replace(" src=\"//", " data-src=\"//")
}

fn message_doc(m: &MessageRow) -> String {
    let body = match &m.body_html_clean {
        Some(h) if !h.trim().is_empty() => block_remote_images(h),
        _ => {
            let esc = m
                .body_text
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            format!("<pre style=\"white-space:pre-wrap;font:inherit\">{esc}</pre>")
        }
    };
    format!(
        "<!doctype html><meta charset=utf-8><base target=_blank>\
         <style>body{{font:14px/1.5 system-ui,sans-serif;margin:8px;color:#222;background:#fff}}\
         img{{max-width:100%}}</style>{body}"
    )
}

pub fn thread_view(
    t: &ThreadRow,
    messages: &[MessageRow],
    reply_from: &str,
    kaihuman_url: &str,
) -> Markup {
    html! {
        article data-thrid=(t.gm_thrid) data-container=(t.container) data-from=(reply_from) {
            header {
                h2 { (t.subject) }
                div.actions {
                    button data-action="reply" hx-get={"/compose?thread=" (t.gm_thrid)} hx-target="#pane" { "Reply" }
                    button data-action="archive" hx-post={"/threads/" (t.gm_thrid) "/container"}
                        hx-vals=r#"{"container":"done"}"# hx-target="#pane" { "Archive" }
                    button data-action="waiting" hx-post={"/threads/" (t.gm_thrid) "/container"}
                        hx-vals=r#"{"container":"waiting"}"# hx-target="#pane" { "Waiting" }
                    button data-action="promote" hx-post={"/threads/" (t.gm_thrid) "/kaihuman"}
                        hx-target="#kaihuman-badge" { "To kaihuman" }
                    span #kaihuman-badge {
                        @if let Some(r) = &t.kaihuman_ref { (kaihuman_badge(r, kaihuman_url)) }
                    }
                }
            }
            @for m in messages {
                section.message {
                    div.meta {
                        strong { (if m.from_name.is_empty() { &m.from_addr } else { &m.from_name }) }
                        " <" (m.from_addr) "> " time { (fmt_time(m.received_at)) }
                    }
                    iframe sandbox="allow-popups allow-popups-to-escape-sandbox"
                        srcdoc=(message_doc(m)) {}
                    @if m.body_html_clean.as_deref().is_some_and(|h| h.contains(" data-src=\"") || block_remote_images(h) != h) {
                        button.load-images type="button" { "Load remote images" }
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
    html! {
        form #compose hx-post="/send" hx-target="#toast-root" hx-swap="innerHTML" {
            @if let Some(t) = init.thread { input type="hidden" name="thread" value=(t); }
            select name="from" {
                @for i in identities {
                    option value=(i.email) selected[i.email.eq_ignore_ascii_case(init.from)] {
                        (i.name) " <" (i.email) ">"
                    }
                }
            }
            input name="to" placeholder="to" value=(init.to) required;
            input name="cc" placeholder="cc";
            input name="subject" placeholder="subject" value=(init.subject);
            textarea name="body" rows="14" placeholder="Markdown…" data-island="composer" {}
            button type="submit" { "Send" }
        }
    }
}

pub fn toast(outbox_id: &str, secs: i64) -> Markup {
    html! {
        div.toast data-island="undo-toast" data-outbox-id=(outbox_id) data-seconds=(secs) { "Sending…" }
    }
}

pub fn note(msg: &str) -> Markup {
    html! { p.note { (msg) } }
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
    fn deep_link_rewrites_shell() {
        let s = shell().into_string();
        let d = deep_link_shell(&s, Container::Waiting, 42);
        assert!(d.contains(r#"hx-get="/containers/waiting""#), "{d}");
        assert!(
            d.contains(r#"<main id="pane" hx-get="/threads/42" hx-trigger="load">"#),
            "{d}"
        );
        assert_eq!(url_escape("@a.b+c"), "%40a.b%2Bc");
    }

    #[test]
    fn images_blocked() {
        let s = block_remote_images(r#"<img src="https://t.x/p.gif"><img src="cid:1">"#);
        assert!(s.contains(r#"data-src="https://t.x/p.gif""#));
        assert!(s.contains(r#" src="cid:1""#));
    }
}
