//! `GET /security/agents/help`: read-only how-to for the Agent API. Static text plus three live
//! values that are safe to show: base URL, enabled yes/no and whether Anthropic ranges are set.
//! No token, secret or client id is ever rendered here.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use maud::{DOCTYPE, Markup, html};

use super::AppState;
use super::auth_templates::auth_script;
use super::templates::icon;
use crate::config::Config;

pub fn router() -> Router<AppState> {
    Router::new().route("/security/agents/help", get(page))
}

async fn page(State(s): State<AppState>) -> Response {
    let mut res = view(&s.cfg).into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

const READ: &str = "whoami, search_mail, list_mail, get_thread, list_labels, list_projects, find_contacts, list_events";
const ORGANIZE: &str = "set_labels, move_thread, set_todo, mark_read, set_project";
const DRAFTS: &str = "save_draft, list_drafts, get_draft, delete_draft, request_send";

const CLI_FILE: &str = "# 1. Create a personal token on the Agent access page (needs a passkey).\n# 2. Put it in a file that only you can read:\numask 077\nmkdir -p ~/.config/email-agent\nprintf '%s' '<paste token>' > ~/.config/email-agent/token\nchmod 600 ~/.config/email-agent/token\n";

fn cli_env(base: &str) -> String {
    format!(
        "export EMAIL_AGENT_URL={base}\nexport EMAIL_AGENT_TOKEN_FILE=~/.config/email-agent/token\n"
    )
}

const CLI_CMDS: &str = "email-agent whoami\nemail-agent search 'from:alice newer_than:7d'\nemail-agent thread 1234\nemail-agent draft save '{\"to\":[\"alice@example.com\"],\"subject\":\"Hi\",\"body\":\"Text\"}'\nemail-agent draft list\nemail-agent --json list needs-answer\n";

fn code(label: &str, text: &str) -> Markup {
    html! {
        div.codeblock {
            div.codehead {
                span.muted.small { (label) }
                button.btn.btn-ghost.copy type="button" data-copy { "Copy" }
            }
            pre { code { (text) } }
        }
    }
}

fn mcp_url(cfg: &Config) -> String {
    format!("{}/mcp", cfg.server.base_url.trim_end_matches('/'))
}

fn card(part: &str, title: &str, sub: &str, body: Markup) -> Markup {
    html! {
        section.sec-card data-part=(part) {
            div.sec-head { h2 { (title) } p.muted { (sub) } }
            (body)
        }
    }
}

pub fn view(cfg: &Config) -> Markup {
    let base = cfg.server.base_url.trim_end_matches('/').to_string();
    let on = cfg.agent.enabled;
    let ranges = !cfg.agent.anthropic_cidrs.is_empty();
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                meta name="referrer" content="no-referrer";
                title { "Agent access help" }
                link rel="icon" href="/favicon.svg" type="image/svg+xml";
                script src="/theme-init.js" {}
                link rel="stylesheet" href=(super::asset_url("assets/app.css"));
            }
            body.sec-body {
                main #agent-help.pane-page.sec.ag.ah {
                    header.pane-head {
                        a.btn.btn-ghost.btn-icon.back href="/security/agents" aria-label="Back to agent access" title="Back to agent access" { (icon("back")) }
                        div.pane-title {
                            h1 { "Agent access help" }
                            p.muted { "How to connect an agent, what it can do, and how to stop it." }
                        }
                    }
                    section.sec-card data-part="status" {
                        ul.sec-facts {
                            li data-fact="enabled" data-state=(if on { "on" } else { "off" }) {
                                span.sec-ico { (icon("shield")) }
                                span.sec-lbl { "Agent access" }
                                span.sec-val { span.sec-dot.on[on] {} (if on { "On" } else { "Off in config" }) }
                            }
                            li data-fact="net" data-state=(if ranges { "set" } else { "unset" }) {
                                span.sec-ico { (icon("lock")) }
                                span.sec-lbl { "Network class" }
                                span.sec-val { (if ranges { "Anthropic ranges set" } else { "Anthropic ranges not set" }) }
                            }
                            li data-fact="base" {
                                span.sec-ico { (icon("key")) }
                                span.sec-lbl { "Base URL" }
                                span.sec-val { code { (base) } }
                            }
                        }
                        @if !on {
                            p.ag-off { "Agent access is off. Set " code { "[agent] enabled = true" } " in the config first. See " code { "docs/deploy.md" } ", \"Agent access\"." }
                        } @else if !ranges {
                            p.ag-off { "No Anthropic ranges are set. A grant with network \"Anthropic\" is refused until " code { "anthropic_cidrs" } " is set." }
                        }
                        p.muted { a href="/security/agents" { "Agent access page" } " · " a href="/security" { "Security" } }
                    }
                    (card("can", "1. What agents can and cannot do", "18 tools, three groups.", html! {
                        dl.ag-kv {
                            dt { "Read (8)" } dd { code { (READ) } }
                            dt { "Organize (5)" } dd { code { (ORGANIZE) } }
                            dt { "Drafts (5)" } dd { code { (DRAFTS) } }
                        }
                        ul.ah-list {
                            li { strong { "An agent never sends mail." } " " code { "request_send" } " only marks a draft. You send it from the composer." }
                            li { strong { "Withheld mail." } " For sign-in, reset and code mail, and for senders in the Screener, the agent gets the sender and subject, not the text." }
                            li { strong { "Limits." } " 60 calls a minute in all, 30 searches a minute, 100 message reads an hour (500 a day), 20 draft saves an hour, 120 organize calls an hour, 10 send requests an hour (30 a day)." }
                            li { strong { "Strikes." } " 20 refused calls in 10 minutes suspend the grant. You resume it on the Agent access page." }
                            li { strong { "Pause switch." } " Pause makes every agent call answer 503. Tokens stay valid." }
                        }
                    }))
                    (card("claude", "2. Connect Claude (claude.ai or Claude Code cloud)", "A custom connector. Needs a passkey.", html! {
                        ol.ah-steps {
                            li { "On the " a href="/security/agents" { "Agent access page" } ", confirm with your passkey. Create a client: name \"Claude\", network Anthropic, redirect claude.ai." }
                            li { "Copy the client id and secret. They show once." }
                            li { "In Claude, open Settings, Connectors, Add custom connector. Use this URL:" }
                        }
                        (code("MCP URL", &mcp_url(cfg)))
                        ol.ah-steps start="4" {
                            li { "Enter the client id and secret under Advanced settings." }
                            li { "On the Agent access page, press " strong { "Connect" } " on the client. The pairing window is open for 10 minutes." }
                            li { "In Claude, press Connect. The consent page opens in this app." }
                        }
                        p { "The consent page shows the client name, where it returns to and the network. It asks you to:" }
                        ul.ah-list {
                            li { "confirm with your passkey (if the confirmation is old);" }
                            li { "tick the scopes you want. Tick only what you need;" }
                            li { "choose how long the grant lives (1 to 30 days; 7 is the default);" }
                            li { "press Allow. Deny is the default button." }
                        }
                        p.muted { "Continue only if you started this in Claude yourself, just now." }
                    }))
                    (card("cli", "3. Claude Code local and the CLI", "A personal token and the email-agent program.", html! {
                        ol.ah-steps {
                            li { "On the " a href="/security/agents" { "Agent access page" } ", create a personal token. Pick a name, scopes, 1 to 7 days and the addresses it may be used from (your own IPs or ranges, or Anthropic's ranges for Claude Code in the cloud). It shows once." }
                            li { "Save it to a file with mode 0600. The program refuses a file that others can read." }
                        }
                        (code("Token file", CLI_FILE))
                        p { "Set the two variables:" }
                        (code("Environment", &cli_env(&base)))
                        p { "Run commands. The token is never an argument and is never printed." }
                        (code("Commands", CLI_CMDS))
                        p { "A personal token holds read scopes and " code { "drafts.write" } " only. It cannot organize mail. Calls from other addresses are refused, and a call from a new address sends you a notification. Plain http works on localhost only." }
                        table.ah-codes {
                            thead { tr { th { "Exit code" } th { "Meaning" } } }
                            tbody {
                                tr { td { "0" } td { "ok" } }
                                tr { td { "1" } td { "error" } }
                                tr { td { "2" } td { "usage or config (URL, token file, mode)" } }
                                tr { td { "3" } td { "401: token missing, expired or revoked" } }
                                tr { td { "4" } td { "403: the token lacks the scope" } }
                                tr { td { "5" } td { "429: too many calls, wait" } }
                                tr { td { "6" } td { "503: agent access is paused or off" } }
                            }
                        }
                        p.muted { "Claude Code can also use the connector from part 2. Add the MCP URL with " code { "claude mcp add --transport http mail <url>" } "." }
                    }))
                    (card("review", "4. Review agent drafts", "Nothing leaves until you press Send.", html! {
                        ol.ah-steps {
                            li { "Open the draft: palette, \"Drafts…\" (or the Agent drafts list)." }
                            li { "A banner at the top reads \"Written by <client>\". \"Send requested\" means the agent asked you to send it." }
                            li { "Read the recipients and the text. Change them if needed." }
                            li { "A recipient you never wrote to has a \"First contact\" tick. Tick \"I know this recipient\" for each one. Send stays blocked until you do. The server checks it again." }
                            li { "Press Send to send it. To refuse, discard the draft." }
                        }
                    }))
                    (card("revoke", "5. Revoke, pause and audit log", "Three ways to stop an agent.", html! {
                        ul.ah-list {
                            li { strong { "Revoke one grant." } " Grants, Revoke. Its calls answer 401 at once." }
                            li { strong { "Disable a client." } " Clients, Disable. Its grants are revoked." }
                            li { strong { "Revoke all." } " Deletes every grant, token and pending sign-in." }
                            li { strong { "Pause." } " One click, no confirmation. Resuming needs a passkey confirmation." }
                            li { strong { "Audit log." } " The Agent access page lists every call: time, grant, tool, result and item count. Filter by grant, tool or day. The log keeps no mail text." }
                        }
                        p { a.btn.btn-primary href="/security/agents" { "Open Agent access" } }
                    }))
                }
                (auth_script())
            }
        }
    }
}
