//! Markup of `/security/agents` (agent API WP-A): status, clients, grants, personal tokens and
//! the audit log. Everything dynamic goes through maud's escaping; no inline script or handler.

use maud::{DOCTYPE, Markup, html};

use super::auth_templates::auth_script;
use super::security_routes::utc;
use super::templates::icon;
use crate::agent::audit::Entry;
use crate::agent::clients;
use crate::agent::contract::Scope;
use crate::agent::tokens::PERSONAL_SCOPES;
use crate::db::agent_auth::{ClientRow, GrantRow};

/// Step-up state of the session looking at the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stepup {
    Open,
    Locked,
    Fresh,
}

/// A secret shown exactly once (it only ever sits in the body of a 200 answer).
pub enum Reveal {
    Client {
        id: String,
        name: String,
        secret: String,
    },
    Token {
        name: String,
        raw: String,
    },
}

pub struct Model<'a> {
    pub enabled: bool,
    pub paused: bool,
    pub clients: &'a [ClientRow],
    pub grants: &'a [GrantRow],
    /// Addresses each grant was used from, by grant id (newest first).
    pub ips: &'a std::collections::HashMap<String, Vec<String>>,
    pub log: &'a [Entry],
    pub events: &'a [String],
    pub filter_grant: &'a str,
    pub filter_event: &'a str,
    pub filter_day: &'a str,
    pub stepup: Stepup,
    /// Step-up is fresh enough (<= 2 min) for a personal token.
    pub fresh: bool,
    pub stepup_until: i64,
    pub now: i64,
    pub flash: Option<(bool, &'static str)>,
    pub flash_stepup: bool,
    pub reveal: Option<&'a Reveal>,
}

/// Text of a flash code (`?ok=` / `?err=`); unknown codes give None for ok and a generic error.
pub fn message(ok: Option<&str>, err: Option<&str>) -> Option<(bool, &'static str)> {
    if let Some(c) = ok {
        return Some((
            false,
            match c {
                "connect" => "Pairing window open: connect the client within 10 minutes.",
                "disabled" => "Client disabled and its grants revoked.",
                "revoked" => "Grant revoked.",
                "resumed" => "Grant resumed.",
                "pause" => "Agents paused: every agent call answers 503.",
                "unpause" => "Agents resumed.",
                "revoked_all" => "All grants and tokens revoked.",
                _ => return None,
            },
        ));
    }
    let c = err?;
    Some((
        true,
        match c {
            "stepup" => "That change needs a recent confirmation. Confirm below, then try again.",
            "passkey" => "Personal tokens need a registered passkey. Add one on the Security page.",
            "name" => "Give it a name (1-64 characters).",
            "net" => "Choose a network: anthropic, any, or (personal tokens) only these addresses.",
            "redirect" => "Pick at least one redirect address (a localhost port is 1024-65535).",
            "scope" => "A personal token can hold read scopes and drafts.write only.",
            "life" => "A personal token lives 1 to 7 days.",
            "addrs" => {
                "List 1 to 16 addresses or ranges (IPv4 /16 or narrower, IPv6 /32 or narrower), separated by commas or spaces."
            }
            "limit" => "Too many clients; disable one first.",
            "notfound" => "That entry no longer exists or is not active.",
            "form" => "The form could not be read.",
            _ => "Something went wrong; try again.",
        },
    ))
}

fn grant_state(g: &GrantRow, now: i64) -> &'static str {
    if g.revoked_at.is_some() {
        "revoked"
    } else if g.expires_at <= now {
        "expired"
    } else if g.suspended_at.is_some() {
        "suspended"
    } else {
        "live"
    }
}

fn hm(ts: i64) -> String {
    utc(ts)
        .split_once(' ')
        .map(|x| x.1.to_string())
        .unwrap_or_default()
}

fn card_head(title: &str, count: Option<usize>, sub: &str) -> Markup {
    html! {
        div.sec-head {
            h2 { (title) @if let Some(n) = count { span.sec-count { (n) } } }
            p.muted { (sub) }
        }
    }
}

fn reveal(r: &Reveal) -> Markup {
    html! {
        section.sec-card.ag-reveal data-section="reveal" role="status" {
            @match r {
                Reveal::Client { id, name, secret } => {
                    (card_head("Client created", None, "Copy now, it is not shown again."))
                    p { "Client " strong { (name) } }
                    dl.ag-kv {
                        dt { "Client id" } dd { code.ag-secret data-client-id { (id) } }
                        dt { "Client secret" } dd { code.ag-secret data-secret { (secret) } }
                    }
                    p.muted { "Enter both in the agent's connector settings, then press Connect on the client." }
                }
                Reveal::Token { name, raw } => {
                    (card_head("Personal token created", None, "Copy now, it is not shown again."))
                    p { "Token " strong { (name) } }
                    dl.ag-kv { dt { "Token" } dd { code.ag-secret data-secret { (raw) } } }
                    p.muted { "Put it in a file with mode 0600 and point EMAIL_AGENT_TOKEN_FILE at it." }
                }
            }
        }
    }
}

fn status(m: &Model) -> Markup {
    let live = m
        .grants
        .iter()
        .filter(|g| grant_state(g, m.now) == "live")
        .count();
    html! {
        section.sec-card data-section="status" {
            (card_head("Agent access", None, "OAuth clients, grants and tokens that let an agent read your mail."))
            @if !m.enabled {
                p.ag-off data-agent-off { "Agent access is off in config (" code { "[agent] enabled" } ")." }
            }
            ul.sec-facts {
                li data-fact="paused" data-state=(if m.paused { "paused" } else { "running" }) {
                    span.sec-ico { (icon("shield")) }
                    span.sec-lbl { "Agents" }
                    span.sec-val { span.sec-dot.on[!m.paused] {} (if m.paused { "Paused" } else { "Running" }) }
                }
                li data-fact="clients" {
                    span.sec-ico { (icon("key")) }
                    span.sec-lbl { "Clients" }
                    span.sec-val { (m.clients.len()) }
                }
                li data-fact="grants" {
                    span.sec-ico { (icon("lock")) }
                    span.sec-lbl { "Live grants" }
                    span.sec-val { (live) }
                }
            }
            (stepup_box(m))
            div.sec-danger {
                div.sec-main {
                    @if m.paused {
                        strong { "Agents are paused" }
                        span.muted { "Tokens stay valid; every call answers 503. Resuming needs a passkey confirmation." }
                    } @else {
                        strong { "Pause agents" }
                        span.muted { "One click, no confirmation: every agent call answers 503 until you resume." }
                    }
                }
                @if m.paused {
                    form method="post" action="/security/agents/unpause" { button.btn.btn-primary type="submit" { "Resume agents" } }
                } @else {
                    form method="post" action="/security/agents/pause" { button.btn.btn-danger type="submit" { "Pause agents" } }
                }
            }
            div.sec-danger {
                div.sec-main {
                    strong { "Revoke all" }
                    span.muted { "Deletes every grant, token and pending sign-in of every agent." }
                }
                form method="post" action="/security/agents/revoke-all" { button.btn.btn-danger type="submit" { "Revoke all" } }
            }
            p.error.sec-msg data-auth-msg hidden {}
        }
    }
}

fn stepup_box(m: &Model) -> Markup {
    let state = match m.stepup {
        Stepup::Open => "open",
        Stepup::Locked => "locked",
        Stepup::Fresh => "fresh",
    };
    html! {
        div.sec-stepup data-stepup=(state) data-attn[m.flash_stepup] {
            @match m.stepup {
                Stepup::Open => {
                    span.sec-ico { (icon("unlock")) }
                    div.sec-main {
                        strong { "Changes unlocked" }
                        span.muted { "Confirmed until " (hm(m.stepup_until)) " UTC." }
                    }
                }
                Stepup::Locked => {
                    span.sec-ico { (icon("lock")) }
                    div.sec-main {
                        strong { "Changes are locked" }
                        span.muted { "New clients, pairing, resuming and personal tokens need a passkey confirmation." }
                    }
                    button.btn.btn-primary type="button" data-auth="stepup" { (icon("key")) "Confirm with passkey" }
                }
                Stepup::Fresh => {
                    span.sec-ico { (icon("lock")) }
                    div.sec-main {
                        strong { "Changes need a fresh login" }
                        span.muted { "With no passkey yet, the 10 minutes after a login allow changes. Log out and sign in again." }
                    }
                }
            }
        }
    }
}

fn clients_card(m: &Model) -> Markup {
    html! {
        section.sec-card data-section="clients" {
            (card_head("Clients", Some(m.clients.len()), "Pre-registered connectors, each with a fixed redirect list."))
            @if m.clients.is_empty() {
                div.sec-empty { span.sec-ico { (icon("key")) } p { "No client yet. Create one below." } }
            } @else {
                ul.sec-list {
                    @for c in m.clients {
                        li.sec-row.ag-row data-client=(c.id) data-disabled[c.disabled] {
                            span.sec-ico { (icon("key")) }
                            div.sec-main {
                                strong { (c.name) @if c.disabled { " " span.chip { "Disabled" } } }
                                span.muted { code { (c.id) } " · network " (c.net) " · created " (utc(c.created_at)) " UTC" }
                                span.muted.ag-redirects {
                                    @for r in &c.redirects { code { (r) } " " }
                                }
                                span.muted data-connect=(if c.connect_until > m.now { "open" } else { "closed" }) {
                                    @if c.connect_until > m.now { "Pairing open until " (hm(c.connect_until)) " UTC" }
                                    @else { "Pairing closed" }
                                }
                            }
                            @if !c.disabled {
                                div.sec-acts {
                                    form method="post" action={"/security/agents/clients/" (c.id) "/connect"} {
                                        button.btn.btn-sm.btn-primary type="submit" { "Connect" }
                                    }
                                    form method="post" action={"/security/agents/clients/" (c.id) "/disable"} {
                                        button.btn.btn-sm.btn-danger type="submit" { "Disable" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            form.sec-form.ag-form method="post" action="/security/agents/clients" data-form="client" {
                h3 { "New client" }
                div.sec-fields {
                    label.sec-field { span { "Name" }
                        input.sec-input type="text" name="name" maxlength="64" required placeholder="e.g. Claude"; }
                    label.sec-field { span { "Network" }
                        select.sec-input name="net" {
                            option value="anthropic" selected { "anthropic (published ranges only)" }
                            option value="any" { "any" }
                        } }
                }
                fieldset.ag-checks {
                    legend { "Redirect addresses" }
                    label { input type="checkbox" name="claude_ai" value="1" checked; " claude.ai " code { (clients::CLAUDE_AI) } }
                    label { input type="checkbox" name="claude_com" value="1"; " claude.com " code { (clients::CLAUDE_COM) } }
                    label.ag-port { " localhost port "
                        input.sec-input type="number" name="port" min="1024" max="65535" placeholder="e.g. 33418" aria-label="Localhost callback port"; }
                }
                button.btn.btn-primary type="submit" { "Create client" }
            }
        }
    }
}

fn grants_card(m: &Model) -> Markup {
    html! {
        section.sec-card data-section="grants" {
            (card_head("Grants", Some(m.grants.len()), "What each connected agent may do, and when it last did it."))
            @if m.grants.is_empty() {
                div.sec-empty { span.sec-ico { (icon("lock")) } p { "No grants yet." } }
            } @else {
                ul.sec-list {
                    @for g in m.grants {
                        @let st = grant_state(g, m.now);
                        li.sec-row.ag-row data-grant=(g.id) data-state=(st) {
                            span.sec-ico { (icon("shield")) }
                            div.sec-main {
                                strong { (g.name) " " span.chip.ag-state { (st) }
                                    @if g.personal { " " span.chip { "Personal" } } }
                                span.muted { code { (g.id) } " · " (g.scopes) " · network " (g.net) }
                                span.muted {
                                    "Created " (utc(g.created_at)) " UTC · expires " (utc(g.expires_at)) " UTC · last use "
                                    @if let Some(l) = g.last_used_at { (utc(l)) " UTC" } @else { "never" }
                                }
                                @if let Some(ips) = m.ips.get(&g.id).filter(|v| !v.is_empty()) {
                                    span.muted data-ips { "Used from " (ips.join(", ")) }
                                }
                            }
                            div.sec-acts {
                                a.btn.btn-sm.btn-ghost href={"/security/agents?grant=" (g.id)} { "Log" }
                                @if st == "suspended" {
                                    form method="post" action={"/security/agents/grants/" (g.id) "/resume"} {
                                        button.btn.btn-sm.btn-primary type="submit" { "Resume" }
                                    }
                                }
                                @if g.revoked_at.is_none() {
                                    form method="post" action={"/security/agents/grants/" (g.id) "/revoke"} {
                                        button.btn.btn-sm.btn-danger type="submit" { "Revoke" }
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

fn scope_label(s: Scope) -> &'static str {
    s.name()
}

fn personal_card(m: &Model) -> Markup {
    html! {
        section.sec-card data-section="personal" {
            (card_head("Personal token", None, "For scripts and the command line. Read scopes and drafts only; never sends."))
            form.sec-form.ag-form method="post" action="/security/agents/personal" data-form="personal" {
                div.sec-fields {
                    label.sec-field { span { "Name" }
                        input.sec-input type="text" name="name" maxlength="64" required placeholder="e.g. laptop cli"; }
                    label.sec-field { span { "Life (days, 1-7)" }
                        input.sec-input type="number" name="days" min="1" max="7" value="7" required; }
                    label.sec-field { span { "Network" }
                        select.sec-input name="net" {
                            option value="addresses" selected { "only these addresses" }
                            option value="anthropic" { "anthropic (published ranges only)" }
                        } }
                    label.sec-field { span { "Addresses" }
                        input.sec-input type="text" name="addresses" maxlength="1024" autocomplete="off"
                            placeholder="e.g. 203.0.113.7, 2001:db8:1::/48"; }
                }
                fieldset.ag-checks {
                    legend { "Scopes" }
                    @for s in PERSONAL_SCOPES {
                        label { input type="checkbox" name="scope" value=(s.name()) checked[matches!(s, Scope::MailSearch | Scope::MailRead)];
                            " " (scope_label(s)) }
                    }
                }
                p.muted { "Calls from any other address are refused. A call from an address this token has not used before sends you a notification. Needs a passkey confirmation from the last two minutes. The token is shown once." }
                @if !m.fresh && m.stepup == Stepup::Locked {
                    button.btn type="button" data-auth="stepup" { (icon("key")) "Confirm with passkey" }
                }
                button.btn.btn-primary type="submit" { "Create token" }
            }
        }
    }
}

fn log_card(m: &Model) -> Markup {
    html! {
        section.sec-card data-section="log" {
            (card_head("Log", Some(m.log.len()), "Newest 200 events, times in UTC. Arguments are short summaries, never mail text."))
            form.ag-filter method="get" action="/security/agents" {
                label.sec-field { span { "Grant" }
                    select.sec-input name="grant" {
                        option value="" { "All" }
                        @for g in m.grants { option value=(g.id) selected[g.id == m.filter_grant] { (g.name) " " (g.id) } }
                    } }
                label.sec-field { span { "Event" }
                    select.sec-input name="event" {
                        option value="" { "All" }
                        @for e in m.events { option value=(e) selected[e == m.filter_event] { (e) } }
                    } }
                label.sec-field { span { "Day (UTC)" }
                    input.sec-input type="date" name="day" value=(m.filter_day); }
                button.btn type="submit" { "Filter" }
                a.btn.btn-ghost href="/security/agents" { "Clear" }
            }
            @if m.log.is_empty() {
                div.sec-empty { span.sec-ico { (icon("lock")) } p { "Nothing logged for this filter." } }
            } @else {
                div.ag-scroll {
                    table.ag-log {
                        thead { tr { th { "Time" } th { "Grant" } th { "IP" } th { "Event" } th { "Args" } th { "Result" } th { "Items" } th { "Bytes" } } }
                        tbody {
                            @for e in m.log {
                                tr {
                                    td { (utc(e.at)) }
                                    td { (e.grant_id.as_deref().unwrap_or("")) }
                                    td { (e.ip.as_deref().unwrap_or("")) }
                                    td { (e.event) }
                                    td { (e.args) }
                                    td { (e.result) }
                                    td { (e.items) }
                                    td { (e.bytes) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn view(m: &Model) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                meta name="referrer" content="no-referrer";
                title { "Agent access" }
                link rel="icon" href="/favicon.svg" type="image/svg+xml";
                script src="/theme-init.js" {}
                link rel="stylesheet" href=(super::asset_url("assets/app.css"));
            }
            body.sec-body {
                main #agents.pane-page.sec.ag {
                    header.pane-head {
                        a.btn.btn-ghost.btn-icon.back href="/security" aria-label="Back to security" title="Back to security" { (icon("back")) }
                        div.pane-title {
                            h1 { "Agent access" }
                            p.muted { "Clients, grants, personal tokens and what agents did. " a href="/security/agents/help" { "How to use it" } "." }
                        }
                    }
                    @if let Some((is_err, text)) = m.flash {
                        div.sec-flash.err[is_err] role="status" data-flash {
                            (icon(if is_err { "x-circle" } else { "check-circle" }))
                            span { (text) }
                        }
                    }
                    @if let Some(r) = m.reveal { (reveal(r)) }
                    (status(m))
                    (clients_card(m))
                    (grants_card(m))
                    (personal_card(m))
                    (log_card(m))
                }
                (auth_script())
            }
        }
    }
}
