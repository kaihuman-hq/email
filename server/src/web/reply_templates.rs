//! Reply view extras (v10-a): mode switch (Reply / Reply all / Forward), quote choice,
//! context of the message being answered, quoted-text box and the "What gets sent" line.
//! Client: `web/src/islands/reply.ts` (+ pure `reply-core.ts`).

use maud::{Markup, html};

use super::templates::{avatar, fmt_time, iso};
use crate::db::threads::MessageRow;
use crate::sender::quote::{Mode, Quote};

pub struct ReplyCtx<'a> {
    pub mode: Mode,
    pub reply_to: &'a str,
    pub all_to: &'a str,
    pub all_cc: &'a str,
    pub re_subject: String,
    pub fwd_subject: String,
    /// The message answered (latest of the thread).
    pub last: &'a MessageRow,
}

/// `Maya` from `Maya Lin` / `maya@x.com`.
pub fn first_name(name: &str, addr: &str) -> String {
    name.split_whitespace()
        .next()
        .map(str::to_string)
        .unwrap_or_else(|| addr.split('@').next().unwrap_or(addr).to_string())
}

/// "Plain text + HTML · quotes Maya's message · threaded in Gmail"; `whose` is `Maya's` /
/// `your`, `None` for a new message. Mirrored by `summary` in `reply-core.ts`.
pub fn summary(mode: Mode, quote: Quote, whose: Option<&str>, attachments: bool) -> String {
    let Some(w) = whose else {
        return "Plain text + HTML · new conversation".into();
    };
    let what = match (mode, quote) {
        (Mode::Forward, _) if attachments => {
            format!("forwards {w} message · attachments included")
        }
        (Mode::Forward, _) => format!("forwards {w} message"),
        (_, Quote::Below) => format!("quotes {w} message"),
        (_, Quote::Selection) => "quotes your selection".into(),
        (_, Quote::None) => "no quote".into(),
    };
    format!("Plain text + HTML · {what} · threaded in Gmail")
}

/// "Plain text + HTML · 3 separate emails to a, b, c · new conversations" for a new message sent
/// separately (first three addresses, then "+n more"). Mirrored by `summaryLine` in `separate-core.ts`.
pub fn summary_separate(to: &[&str]) -> String {
    let shown = to.iter().take(3).copied().collect::<Vec<_>>().join(", ");
    let more = if to.len() > 3 {
        format!(" +{} more", to.len() - 3)
    } else {
        String::new()
    };
    format!(
        "Plain text + HTML · {} separate emails to {shown}{more} · new conversations",
        to.len()
    )
}

/// Whose message is answered: `Maya's`, or `your` for one of ours.
pub fn whose(c: &ReplyCtx<'_>, own: bool) -> String {
    if own {
        "your".into()
    } else {
        format!("{}'s", first_name(&c.last.from_name, &c.last.from_addr))
    }
}

/// First non-empty lines of the original, for the context card.
fn first_lines(text: &str, n: usize) -> String {
    let s = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('>'))
        .take(n)
        .collect::<Vec<_>>()
        .join("\n");
    if s.chars().count() > 360 {
        format!("{}…", s.chars().take(360).collect::<String>())
    } else {
        s
    }
}

fn seg(name: &str, value: &str, label: &str, key: Option<&str>, on: bool) -> Markup {
    html! {
        label.seg-opt {
            input type="radio" name=(name) value=(value) checked[on];
            span { (label) @if let Some(k) = key { " " kbd aria-hidden="true" { (k) } } }
        }
    }
}

/// Mode switch and Instant intro, then the card of the message being answered.
/// `inline` (reply under the thread): no context card, the answered mail is right above.
pub fn head(c: &ReplyCtx<'_>, whose: &str, inline: bool) -> Markup {
    let m = c.last;
    let fwd = c.mode == Mode::Forward;
    let who = if m.from_name.trim().is_empty() {
        &m.from_addr
    } else {
        &m.from_name
    };
    html! {
        div.reply-bar data-island="reply"
            data-to-reply=(c.reply_to) data-to-all=(c.all_to) data-cc-all=(c.all_cc)
            data-subj-re=(c.re_subject) data-subj-fwd=(c.fwd_subject)
            data-whose=(whose) data-att=(u8::from(m.has_attachments))
            data-from-name=(who) data-from-addr=(m.from_addr) data-ts=(m.received_at) {
            fieldset.seg role="radiogroup" aria-label="Reply mode" {
                (seg("mode", "reply", "Reply", None, c.mode == Mode::Reply))
                (seg("mode", "all", "Reply all", None, c.mode == Mode::ReplyAll))
                (seg("mode", "forward", "Forward", None, fwd))
            }
            button.btn.btn-ghost.btn-sm type="button" data-act="intro" hidden[fwd]
                title="Instant intro: reply all, move the sender to Bcc and thank them (Ctrl/⌘ Shift I)" { "Instant intro" }
            input type="hidden" name="tz" value="";
        }
        @if !inline {
        details.reply-ctx data-reply-ctx open {
            summary {
                (avatar(&m.from_name, &m.from_addr))
                span.ctx-who { strong { (who) } " " span.muted { "<" (m.from_addr) ">" } }
                time.muted.small datetime=(iso(m.received_at)) data-ts=(m.received_at) data-long title=(fmt_time(m.received_at)) { (fmt_time(m.received_at)) }
            }
            p.ctx-lines { (first_lines(&m.body_text, 4)) }
        }
        }
    }
}

/// Quote card under the body (compose plan 2.5): the quote choice, then the quoted text.
/// Open for a full reply / forward, closed under the thread (`inline`).
pub fn quote_card(c: &ReplyCtx<'_>, inline: bool) -> Markup {
    let m = c.last;
    let fwd = c.mode == Mode::Forward;
    let who = if m.from_name.trim().is_empty() {
        &m.from_addr
    } else {
        &m.from_name
    };
    html! {
        div.cx-quote {
            fieldset.seg data-quote-choice role="radiogroup" aria-label="Quote" hidden[fwd] {
                (seg("quote", "below", "Quote below", None, true))
                label.seg-opt data-sel-opt title="Select text in the conversation, then press r" {
                    input type="radio" name="quote" value="selection" disabled;
                    span { "Selection only" }
                }
                (seg("quote", "none", "No quote", None, false))
            }
            details.quote-box data-quote-box open[!inline] {
                summary {
                    span.dots aria-hidden="true" { (super::templates::icon("reply")) }
                    @let said = format!("{who} wrote · {}", fmt_time(m.received_at));
                    span data-quote-title data-said=(said) {
                        @if fwd { "Forwarded message" } @else { (said) }
                    }
                    span.muted.small { "show / edit" }
                }
                textarea name="quote_body" rows="6" aria-label="Quoted text" spellcheck="false" { (m.body_text) }
            }
        }
    }
}

/// "What gets sent" line next to Send.
pub fn summary_line(text: &str) -> Markup {
    html! { p.send-summary.muted.small data-send-summary aria-live="polite" { (text) } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_reads_like_a_sentence() {
        assert_eq!(
            summary(Mode::Reply, Quote::Below, Some("Maya's"), false),
            "Plain text + HTML · quotes Maya's message · threaded in Gmail"
        );
        assert_eq!(
            summary(Mode::Forward, Quote::None, Some("your"), true),
            "Plain text + HTML · forwards your message · attachments included · threaded in Gmail"
        );
        assert_eq!(
            summary(Mode::ReplyAll, Quote::None, Some("Bo's"), false),
            "Plain text + HTML · no quote · threaded in Gmail"
        );
        assert_eq!(
            summary(Mode::Reply, Quote::Below, None, false),
            "Plain text + HTML · new conversation"
        );
    }

    #[test]
    fn summary_separate_names_recipients() {
        assert_eq!(
            summary_separate(&["a@x", "b@x"]),
            "Plain text + HTML · 2 separate emails to a@x, b@x · new conversations"
        );
        assert_eq!(
            summary_separate(&["a@x", "b@x", "c@x", "d@x", "e@x"]),
            "Plain text + HTML · 5 separate emails to a@x, b@x, c@x +2 more · new conversations"
        );
    }

    #[test]
    fn first_name_and_lines() {
        assert_eq!(first_name("Maya Lin", "m@x"), "Maya");
        assert_eq!(first_name(" ", "bo@x.com"), "bo");
        assert_eq!(first_name("", "bo@x.com"), "bo");
        assert_eq!(first_lines("a\n\n> q\n b \nc\nd\ne", 3), "a\nb\nc");
    }
}
