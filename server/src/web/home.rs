//! Home (`GET /home?tzo=<minutes>`, WP-B of `docs/plans/home-rules-plan.md`): a year of mail as a
//! heat map, a report for yesterday and the last 7 days, rule runs in detail and an arrival chart
//! (24 h / 7 d / 4 w). Charts are server-rendered SVG; range toggles are radio inputs (CSS
//! `:has`), hover tooltips (`data-tip`) and the remembered range live in the `home.ts` chunk.

use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use maud::{Markup, PreEscaped, html};
use serde::Deserialize;

use super::AppState;
use super::error::AppResult;
use super::routes::my_addrs;
use super::templates::{civil, icon};
use crate::calendar::rfc3339_utc;
use crate::db::home::{self, Range, Report, RuleGroup, local_day};
use crate::db::{DbResult, now_unix};

pub fn router() -> Router<AppState> {
    Router::new().route("/home", get(home_view))
}

#[derive(Deserialize)]
struct HomeQuery {
    tzo: Option<String>,
}

/// Weeks in the heat map (GitHub: 53).
pub const WEEKS: i64 = 53;
/// Senders shown before "Show all".
const TOP: usize = 5;

pub struct Data {
    pub today: i64,
    pub tzo: i64,
    pub now: i64,
    /// Received mail per local day, from [`first_day`] to `today`.
    pub heat: Vec<i64>,
    pub yesterday: Report,
    pub week: Report,
    pub needs_open: i64,
    pub rules: Vec<RuleGroup>,
    pub rule_total: i64,
    pub arrivals: Vec<(Range, Vec<(i64, i64)>)>,
}

/// Monday-based weekday (0 = Monday) of a day number (day 0 = Thursday 1970-01-01).
pub fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

/// First day of the heat map: the Monday `WEEKS - 1` weeks before this week's Monday.
pub fn first_day(today: i64) -> i64 {
    today - weekday(today) - (WEEKS - 1) * 7
}

/// Heat level 0..=4: 0 = no mail, 1..=4 = quarter of the days with mail the count falls in, by
/// mid-rank (ties share one level, so a flat year sits in the middle instead of all darkest).
pub fn levels(counts: &[i64]) -> Vec<u8> {
    let mut nz: Vec<i64> = counts.iter().copied().filter(|n| *n > 0).collect();
    nz.sort_unstable();
    let len = nz.len() as f64;
    counts
        .iter()
        .map(|&n| {
            if n <= 0 {
                return 0;
            }
            let less = nz.partition_point(|x| *x < n) as f64;
            let eq = nz.partition_point(|x| *x <= n) as f64 - less;
            1 + ((4.0 * (less + eq / 2.0) / len) as u8).min(3)
        })
        .collect()
}

/// Yesterday's `y` against the 7-day total `week`: `4× usual`, `+3 vs avg`, `≈ usual`, or
/// nothing when the daily average is under 2 (too small to compare).
pub fn compare(y: i64, week: i64) -> Option<String> {
    let avg = week as f64 / 7.0;
    if avg < 2.0 {
        return None;
    }
    let r = y as f64 / avg;
    if r >= 1.95 {
        // One decimal below 3× (2.3×), whole numbers above (4×).
        let t = if r >= 2.95 {
            format!("{}", r.round())
        } else {
            format!("{r:.1}")
        };
        return Some(format!("{}× usual", t.strip_suffix(".0").unwrap_or(&t)));
    }
    let diff = (y as f64 - avg).round() as i64;
    if (diff.abs() as f64) < (avg * 0.1).max(2.0) {
        return Some("≈ usual".into());
    }
    Some(if diff > 0 {
        format!("+{} vs avg", thousands(diff))
    } else {
        format!("−{} vs avg", thousands(-diff))
    })
}

/// "+N emails from M others" for mail outside the first [`TOP`] senders (`top` = per-sender
/// counts, most first; `received` and `senders` = totals of the period).
pub fn others(top: &[i64], received: i64, senders: i64) -> Option<String> {
    let shown: i64 = top.iter().take(TOP).sum();
    let n = received - shown;
    let m = senders - top.len().min(TOP) as i64;
    if n <= 0 || m <= 0 {
        return None;
    }
    Some(format!(
        "+{} {} from {} {}",
        thousands(n),
        if n == 1 { "email" } else { "emails" },
        thousands(m),
        if m == 1 { "other" } else { "others" }
    ))
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// `Tue 8 Dec 2026`.
pub fn day_label(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!(
        "{} {d} {} {y}",
        WDAYS[weekday(day) as usize],
        MONTHS[(m - 1) as usize]
    )
}

fn mails(n: i64) -> String {
    format!(
        "{} {}",
        thousands(n),
        if n == 1 { "email" } else { "emails" }
    )
}

/// `12,345`.
pub fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Clean axis maximum (1, 2, 5 x 10^k) at or above `max`.
pub fn nice_max(max: i64) -> i64 {
    if max <= 0 {
        return 4;
    }
    let mut step = 1;
    loop {
        for f in [1, 2, 5] {
            if f * step >= max {
                return f * step;
            }
        }
        step *= 10;
    }
}

fn hhmm(ts: i64, tzo: i64) -> String {
    rfc3339_utc(ts - tzo * 60)[11..16].to_string()
}

pub fn load(c: &rusqlite::Connection, me: &[String], now: i64, tzo: i64) -> DbResult<Data> {
    let today = local_day(now, tzo);
    let first = first_day(today);
    let y0 = home::day_start(today - 1, tzo);
    let t0 = home::day_start(today, tzo);
    let w0 = home::day_start(today - 7, tzo);
    let rules = home::rule_groups(c, w0, now + 1)?;
    let mut arrivals = Vec::new();
    for r in Range::ALL {
        arrivals.push((r, home::arrivals(c, r, now, tzo)?));
    }
    Ok(Data {
        today,
        tzo,
        now,
        heat: home::heat(c, me, tzo, first, today)?,
        yesterday: home::report(c, me, tzo, y0, t0)?,
        week: home::report(c, me, tzo, w0, t0)?,
        needs_open: home::needs_answer_open(c)?,
        rule_total: rules.iter().map(|g| g.total).sum(),
        rules,
        arrivals,
    })
}

// ---------------------------------------------------------------- heat map

const CELL: i64 = 11;
const STEP: i64 = 14;
const LEFT: i64 = 30;
const TOP_PAD: i64 = 18;

fn heat_map(d: &Data) -> Markup {
    let first = first_day(d.today);
    let lv = levels(&d.heat);
    let total: i64 = d.heat.iter().sum();
    let active = d.heat.iter().filter(|n| **n > 0).count();
    let (best_i, best_n) = d
        .heat
        .iter()
        .enumerate()
        .max_by_key(|(i, n)| (**n, *i))
        .map(|(i, n)| (i as i64, *n))
        .unwrap_or((0, 0));
    let w = LEFT + WEEKS * STEP + 12;
    let h = TOP_PAD + 7 * STEP;
    let mut cells = String::with_capacity(d.heat.len() * 90);
    for (i, n) in d.heat.iter().enumerate() {
        let day = first + i as i64;
        let (col, row) = ((i as i64) / 7, weekday(day));
        let (x, y) = (LEFT + col * STEP, TOP_PAD + row * STEP);
        cells.push_str(&format!(
            r#"<rect class="hc l{}" x="{x}" y="{y}" width="{CELL}" height="{CELL}" rx="2" data-tip="{} · {}"/>"#,
            lv[i],
            mails(*n),
            day_label(day)
        ));
    }
    let mut months = String::new();
    let cols = (d.heat.len() as i64 + 6) / 7;
    let mut last_x = -100;
    for c in 0..cols {
        let monday = first + c * 7;
        let (_, m, _) = civil(monday);
        let new = c == 0 || civil(monday - 7).1 != m;
        // The first column's month only when the next label is at least 3 columns away.
        let next_new = (1..3).any(|k| civil(monday + k * 7).1 != m);
        let x = LEFT + c * STEP;
        if new && !(c == 0 && next_new) && x - last_x >= 3 * STEP {
            months.push_str(&format!(
                r#"<text class="hm-m" x="{x}" y="11">{}</text>"#,
                MONTHS[(m - 1) as usize]
            ));
            last_x = x;
        }
    }
    let wd = [(0, "Mon"), (2, "Wed"), (4, "Fri")]
        .iter()
        .map(|(r, t)| {
            format!(
                r#"<text class="hm-d" x="0" y="{}">{t}</text>"#,
                TOP_PAD + r * STEP + CELL - 2
            )
        })
        .collect::<String>();
    let label = format!(
        "Received mail per day, last {WEEKS} weeks: {} on {active} days; busiest {} ({}).",
        mails(total),
        day_label(first + best_i),
        thousands(best_n)
    );
    html! {
        section.home-card.home-heat aria-labelledby="home-heat-h" {
            header.home-card-head {
                h2 #home-heat-h { "Mail per day" }
                p.muted { (mails(total)) " in the last year" }
                @if best_n > 0 { p.muted.home-best { "Busiest: " (day_label(first + best_i)) " · " (thousands(best_n)) } }
            }
            div.hm-scroll {
                svg.hm viewBox={"0 0 " (w) " " (h)} role="img" aria-label=(label) preserveAspectRatio="xMinYMin meet" {
                    (PreEscaped(months))
                    (PreEscaped(wd))
                    (PreEscaped(cells))
                }
            }
            div.hm-legend aria-hidden="true" {
                span.muted { "Less" }
                @for l in 0..=4 { svg.hm-key viewBox="0 0 11 11" { rect class={"hc l" (l)} width="11" height="11" rx="2" {} } }
                span.muted { "More" }
            }
        }
    }
}

// ---------------------------------------------------------------- report

fn delta(y: i64, week: i64) -> Markup {
    match compare(y, week) {
        Some(t) => {
            html! { span.delta title={"7-day daily average " (format!("{:.1}", week as f64 / 7.0))} { (t) } }
        }
        None => html! {},
    }
}

fn tile(label: &str, v: &str, extra: Markup) -> Markup {
    html! { div.tile { span.tile-l { (label) } span.tile-v { (v) } (extra) } }
}

fn hour_label(b: Option<(i64, i64)>) -> String {
    match b {
        Some((h, _)) => format!("{h:02}:00"),
        None => "–".into(),
    }
}

fn senders(r: &Report, key: &str) -> Markup {
    let max = r.top.first().map(|s| s.n).unwrap_or(1).max(1);
    let row = |s: &home::Sender| {
        let name = if s.name.trim().is_empty() {
            s.addr.as_str()
        } else {
            s.name.trim()
        };
        html! {
            li {
                a.snd href="#" hx-get={"/search?q=" (urlencode(&format!("from:{}", s.addr)))} hx-target="#list"
                    title={"All mail from " (s.addr)} {
                    span.snd-name { (name) }
                    span.snd-bar style={"--w:" (s.n * 100 / max) "%"} {}
                    span.snd-n { (thousands(s.n)) }
                }
            }
        }
    };
    html! {
        div.home-senders {
            h3 { "Top senders" }
            @if r.top.is_empty() {
                p.muted { "No mail." }
            } @else {
                ol.snd-list { @for s in r.top.iter().take(TOP) { (row(s)) } }
                @if let Some(t) = others(&r.top.iter().map(|s| s.n).collect::<Vec<_>>(), r.received, r.senders) {
                    p.muted.snd-others { (t) }
                }
                @if r.top.len() > TOP {
                    details.snd-all {
                        summary { "Show all " (r.top.len()) @if r.top.len() as i64 >= home::TOP_ALL { "+" } }
                        ol.snd-list start=(TOP + 1) id={"snd-all-" (key)} { @for s in r.top.iter().skip(TOP) { (row(s)) } }
                    }
                }
            }
        }
    }
}

fn urlencode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                o.push(b as char)
            }
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

fn report_panel(d: &Data, r: &Report, key: &str, yesterday: bool) -> Markup {
    let cmp = |y: i64, w: i64| {
        if yesterday {
            delta(y, w)
        } else {
            html! {}
        }
    };
    let w = &d.week;
    html! {
        div.rep-panel data-range=(key) {
            div.rep-hero {
                span.hero-v { (thousands(r.received)) }
                span.hero-l { "received" (cmp(r.received, w.received)) }
            }
            div.tiles {
                (tile("Sent", &thousands(r.sent), cmp(r.sent, w.sent)))
                (tile("Rules run", &thousands(r.rules), cmp(r.rules, w.rules)))
                (tile("Done", &thousands(r.archived), cmp(r.archived, w.archived)))
                (tile("Deleted", &thousands(r.deleted), cmp(r.deleted, w.deleted)))
                (tile("Spam", &thousands(r.spam), cmp(r.spam, w.spam)))
                (tile("Senders", &thousands(r.senders), cmp(r.senders, w.senders)))
                (tile("Busiest hour", &hour_label(r.busiest), html! {
                    @if let Some((_, n)) = r.busiest { span.delta { (mails(n)) } }
                }))
                (tile("Needs answer", &thousands(d.needs_open), html! { span.delta { "open now" } }))
            }
            (senders(r, key))
        }
    }
}

fn report(d: &Data) -> Markup {
    html! {
        section.home-card.home-report aria-labelledby="home-rep-h" {
            header.home-card-head {
                h2 #home-rep-h { "Report" }
                div.home-seg role="radiogroup" aria-label="Report period" {
                    label { input type="radio" name="home-rep" value="y" checked; span { "Yesterday" } }
                    label { input type="radio" name="home-rep" value="w"; span { "Last 7 days" } }
                }
            }
            p.muted.rep-sub {
                span.when-y { (day_label(d.today - 1)) " · vs 7-day average" }
                span.when-w { (day_label(d.today - 7)) " – " (day_label(d.today - 1)) }
            }
            (report_panel(d, &d.yesterday, "y", true))
            (report_panel(d, &d.week, "w", false))
        }
    }
}

// ---------------------------------------------------------------- rule runs

fn rules(d: &Data) -> Markup {
    let max = d.rules.first().map(|g| g.total).unwrap_or(1).max(1);
    html! {
        section.home-card.home-rules aria-labelledby="home-rules-h" {
            header.home-card-head {
                h2 #home-rules-h { "Rules at work" }
                p.muted { (thousands(d.rule_total)) " " @if d.rule_total == 1 { "run" } @else { "runs" } " in the last 7 days" }
                div.head-acts {
                    button.btn.btn-ghost.btn-sm type="button" hx-get="/rules/runs" hx-target="#pane" { "Full log" }
                    button.btn.btn-ghost.btn-sm type="button" hx-get="/smart-rules" hx-target="#pane" { "Edit rules" }
                }
            }
            @if d.rules.is_empty() {
                p.home-none { (icon("rules")) "No rule ran in the last 7 days. Rules file, label and clear mail as it arrives." }
            } @else {
                ul.hr-list {
                    @for g in &d.rules {
                        li { details.hr-rule {
                            summary {
                                span.hr-name { (g.name) }
                                span.hr-acts { @for a in &g.actions { span.chip.hr-act { (a) } } }
                                span.hr-bar style={"--w:" (g.total * 100 / max) "%"} {}
                                span.hr-n { (thousands(g.total)) }
                                span.hr-last.muted title="Last run" { (day_short(local_day(g.last_at, d.tzo), d.today)) " " (hhmm(g.last_at, d.tzo)) }
                            }
                            p.hr-does { "Does: " @for (i, a) in g.actions.iter().enumerate() { @if i > 0 { ", " } (a) } }
                            ol.runs {
                                @for r in &g.runs {
                                    li {
                                        span.run-at.muted { (day_short(local_day(r.at, d.tzo), d.today)) " " (hhmm(r.at, d.tzo)) }
                                        span.run-from { (r.from_addr) }
                                        a.run-subj href="#" hx-get={"/threads/" (r.gm_thrid)} hx-target="#pane" {
                                            @if r.subject.trim().is_empty() { "(no subject)" } @else { (r.subject) }
                                        }
                                        @if r.source == "apply" { span.chip.run-src title="Applied to existing mail" { "applied" } }
                                    }
                                }
                                @if g.total as usize > g.runs.len() {
                                    li.muted.run-more { "and " (thousands(g.total - g.runs.len() as i64)) " more (Full log)" }
                                }
                            }
                        } }
                    }
                }
            }
        }
    }
}

fn day_short(day: i64, today: i64) -> String {
    match today - day {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => {
            let (_, m, dd) = civil(day);
            format!(
                "{} {dd} {}",
                WDAYS[weekday(day) as usize],
                MONTHS[(m - 1) as usize]
            )
        }
    }
}

// ---------------------------------------------------------------- arrivals

const AW: i64 = 720;
const AH: i64 = 200;
const AL: i64 = 36;
const AB: i64 = 22;
const AT: i64 = 16;

fn bar_path(x: f64, w: f64, top: f64, base: f64) -> String {
    let h = base - top;
    if h <= 0.0 {
        return String::new();
    }
    let r = 4f64.min(w / 2.0).min(h);
    format!(
        "M{x:.1} {base:.1}V{:.1}Q{x:.1} {top:.1} {:.1} {top:.1}H{:.1}Q{:.1} {top:.1} {:.1} {:.1}V{base:.1}Z",
        top + r,
        x + r,
        x + w - r,
        x + w,
        x + w,
        top + r
    )
}

fn arrival_chart(d: &Data, range: Range, bars: &[(i64, i64)]) -> Markup {
    let max = bars.iter().map(|b| b.1).max().unwrap_or(0);
    let top = nice_max(max);
    let plot_w = (AW - AL) as f64;
    let base = (AH - AB) as f64;
    let ph = (AH - AB - AT) as f64;
    let slot = plot_w / bars.len() as f64;
    let bw = (slot - 2.0).clamp(2.0, 24.0);
    let total: i64 = bars.iter().map(|b| b.1).sum();
    let max_i = bars.iter().rposition(|b| b.1 == max && max > 0);
    let mut s = String::new();
    for t in [0, top / 2, top] {
        let y = base - ph * t as f64 / top as f64;
        s.push_str(&format!(
            r#"<line class="ar-grid" x1="{AL}" x2="{AW}" y1="{y:.1}" y2="{y:.1}"/><text class="ar-tick" x="{}" y="{:.1}" text-anchor="end">{}</text>"#,
            AL - 6,
            y + 4.0,
            thousands(t)
        ));
    }
    for (i, (at, n)) in bars.iter().enumerate() {
        let x0 = AL as f64 + slot * i as f64;
        let x = x0 + (slot - bw) / 2.0;
        let y = base - ph * *n as f64 / top as f64;
        let (label, tip) = match range {
            Range::Day => {
                let h = hhmm(*at, d.tzo);
                (
                    h[..2].to_string(),
                    format!("{} · {h}–{}", mails(*n), hhmm(at + 3600, d.tzo)),
                )
            }
            _ => {
                let day = local_day(*at, d.tzo);
                let (_, _, dd) = civil(day);
                (
                    if range == Range::Week {
                        WDAYS[weekday(day) as usize].to_string()
                    } else {
                        dd.to_string()
                    },
                    format!("{} · {}", mails(*n), day_label(day)),
                )
            }
        };
        let cls = if i + 1 == bars.len() {
            "ar-bar now"
        } else {
            "ar-bar"
        };
        s.push_str(&format!(
            r#"<g class="ar-col" data-tip="{tip}"><rect class="ar-hit" x="{x0:.1}" y="{AT}" width="{slot:.1}" height="{:.1}"/><path class="{cls}" d="{}"/></g>"#,
            base - AT as f64,
            bar_path(x, bw, y, base)
        ));
        let show = match range {
            Range::Day => i % 3 == bars.len().saturating_sub(1) % 3,
            Range::Week => true,
            Range::Month => i % 7 == bars.len().saturating_sub(1) % 7,
        };
        if show {
            s.push_str(&format!(
                r#"<text class="ar-x" x="{:.1}" y="{}" text-anchor="middle">{label}</text>"#,
                x0 + slot / 2.0,
                AH - 6
            ));
        }
        if Some(i) == max_i {
            s.push_str(&format!(
                r#"<text class="ar-v" x="{:.1}" y="{:.1}" text-anchor="middle">{}</text>"#,
                x0 + slot / 2.0,
                y - 5.0,
                thousands(*n)
            ));
        }
    }
    s.push_str(&format!(
        r#"<line class="ar-base" x1="{AL}" x2="{AW}" y1="{base:.1}" y2="{base:.1}"/>"#
    ));
    let what = match range {
        Range::Day => "in the last 24 hours, per hour",
        Range::Week => "in the last 7 days, per day",
        Range::Month => "in the last 4 weeks, per day",
    };
    html! {
        div.ar-panel data-range=(range.key()) {
            p.muted.ar-sum { (mails(total)) " " (what) }
            svg.ar viewBox={"0 0 " (AW) " " (AH)} role="img" aria-label={"Mail arrivals " (what) ": " (mails(total)) "; most " (thousands(max)) "."} {
                (PreEscaped(s))
            }
            details.ar-table {
                summary { "Table" }
                table {
                    thead { tr { th { "When" } th { "Emails" } } }
                    tbody {
                        @for (at, n) in bars.iter().rev() {
                            tr {
                                td { @if range == Range::Day { (day_short(local_day(*at, d.tzo), d.today)) " " (hhmm(*at, d.tzo)) } @else { (day_label(local_day(*at, d.tzo))) } }
                                td { (thousands(*n)) }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn arrivals(d: &Data) -> Markup {
    html! {
        section.home-card.home-arrivals aria-labelledby="home-ar-h" {
            header.home-card-head {
                h2 #home-ar-h { "Arrivals" }
                div.home-seg role="radiogroup" aria-label="Arrival range" {
                    @for (i, r) in Range::ALL.iter().enumerate() {
                        label { input type="radio" name="home-ar" value=(r.key()) checked[i == 0]; span { (r.key()) } }
                    }
                }
            }
            @for (r, bars) in &d.arrivals { (arrival_chart(d, *r, bars)) }
        }
    }
}

// ---------------------------------------------------------------- page

pub fn page(d: &Data) -> Markup {
    html! {
        header.list-head.home-head {
            div {
                h1 { "Home" }
                p.muted { (day_label(d.today)) " · " (mails(d.yesterday.received)) " yesterday" }
            }
        }
        div.home data-now=(d.now) {
            (heat_map(d))
            div.home-row {
                (report(d))
                div.home-col {
                    (arrivals(d))
                    (rules(d))
                }
            }
        }
    }
}

/// Browser `getTimezoneOffset` minutes from a query value: unparsable = 0, clamped to +-14 h.
pub(crate) fn parse_tzo(raw: Option<&str>) -> i64 {
    raw.and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(-840, 840)
}

async fn home_view(State(s): State<AppState>, Query(q): Query<HomeQuery>) -> AppResult<Markup> {
    let tzo = parse_tzo(q.tzo.as_deref());
    let now = now_unix();
    let me = my_addrs(&s);
    let d = s.db.call(move |c| load(c, &me, now, tzo)).await?;
    Ok(page(&d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekday_and_first_day_start_on_monday() {
        // 2026-12-12 is a Saturday.
        let sat = 20_799;
        assert_eq!(day_label(sat), "Sat 12 Dec 2026");
        assert_eq!(weekday(sat), 5);
        let f = first_day(sat);
        assert_eq!(weekday(f), 0);
        assert_eq!((sat - f) / 7, WEEKS - 1);
    }

    fn share(lv: &[u8], l: u8) -> usize {
        lv.iter().filter(|x| **x == l).count()
    }

    #[test]
    fn levels_keep_zero_and_empty() {
        assert_eq!(levels(&[]), Vec::<u8>::new());
        assert_eq!(levels(&[0, 0]), vec![0, 0]);
        assert_eq!(levels(&[0, 5, 5]), vec![0, 3, 3]);
    }

    #[test]
    fn levels_spread_even_data_over_four_steps() {
        // A busy year: weekdays 30..40, weekends 8..12. Few days may be darkest.
        let counts: Vec<i64> = (0..371)
            .map(|i| if i % 7 >= 5 { 8 + i % 5 } else { 30 + i % 11 })
            .collect();
        let lv = levels(&counts);
        for l in 1..=4 {
            assert!(share(&lv, l) > 0, "level {l} unused: {lv:?}");
        }
        assert!(share(&lv, 4) * 3 < counts.len(), "too many darkest");
        // Weekends are lighter than weekdays.
        assert!(lv[5] < lv[0] && lv[6] < lv[1]);
    }

    #[test]
    fn levels_order_follows_counts_and_one_outlier_does_not_flatten() {
        let mut counts: Vec<i64> = (1..=100).collect();
        counts.push(5000);
        let lv = levels(&counts);
        assert!(lv.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(lv[0], 1);
        assert_eq!(*lv.last().unwrap(), 4);
        assert!(share(&lv, 2) > 10 && share(&lv, 3) > 10, "{lv:?}");
    }

    #[test]
    fn compare_text_is_compact() {
        // 7-day totals; avg = week / 7.
        assert_eq!(compare(0, 0), None);
        assert_eq!(compare(3, 7), None, "avg 1: too small to compare");
        assert_eq!(compare(45, 77).as_deref(), Some("4× usual"));
        assert_eq!(compare(59, 7 * 26).as_deref(), Some("2.3× usual"));
        assert_eq!(compare(41, 7 * 41).as_deref(), Some("≈ usual"));
        assert_eq!(compare(19, 7 * 18).as_deref(), Some("≈ usual"));
        assert_eq!(compare(14, 7 * 11).as_deref(), Some("+3 vs avg"));
        assert_eq!(compare(4, 7 * 20).as_deref(), Some("−16 vs avg"));
        assert_eq!(compare(0, 7 * 20).as_deref(), Some("−20 vs avg"));
    }

    #[test]
    fn others_line_counts_mail_outside_the_top() {
        assert_eq!(others(&[10, 5, 4, 3, 2], 24, 5), None);
        assert_eq!(
            others(&[10, 5, 4, 3, 2, 1, 1], 30, 9).as_deref(),
            Some("+6 emails from 4 others")
        );
        assert_eq!(
            others(&[1, 1, 1, 1, 1, 1], 6, 6).as_deref(),
            Some("+1 email from 1 other")
        );
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(12), "12");
        assert_eq!(nice_max(0), 4);
        assert_eq!(nice_max(7), 10);
        assert_eq!(nice_max(11), 20);
        assert_eq!(nice_max(130), 200);
        assert_eq!(nice_max(500), 500);
    }

    #[test]
    fn bar_path_rounds_only_the_top() {
        let p = bar_path(10.0, 20.0, 50.0, 100.0);
        assert!(p.starts_with("M10.0 100.0V54.0Q"), "{p}");
        assert!(bar_path(0.0, 10.0, 100.0, 100.0).is_empty());
    }
}
