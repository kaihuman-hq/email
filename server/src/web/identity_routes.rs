//! Read-only "Sending addresses" page (`GET /identities`): identities as the server sees them,
//! provider-secret status (env var NAMES only, never values), and copyable how-to commands
//! plus a TOML snippet generated from the live config. See `docs/deploy.md`, "Sending addresses".

use axum::Router;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use maud::{Markup, html};

use super::AppState;
use super::error::AppResult;
use super::templates::back_button;
use crate::config::{Config, GMAIL_PROVIDER, ProviderConfig, resolve_secret};
use crate::db::signatures;

pub fn router() -> Router<AppState> {
    Router::new().route("/identities", get(page))
}

async fn page(State(s): State<AppState>) -> AppResult<impl IntoResponse> {
    let ids = s.cfg.identities.clone();
    let sigs = s.db.call(move |c| signatures::list(c, &ids)).await?;
    let with_sig: Vec<String> = sigs
        .into_iter()
        .filter(|g| !g.body.trim().is_empty())
        .map(|g| g.address)
        .collect();
    Ok(view(&s.cfg, &with_sig, &|n| resolve_secret(n).is_ok()))
}

/// TOML basic string (quoted, escaped).
fn q(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

/// Env var names a provider reads its secrets from.
fn secret_names(cfg: &Config, p: &ProviderConfig) -> Vec<String> {
    match p {
        ProviderConfig::Cloudflare { api_token_env, .. } => vec![api_token_env.clone()],
        ProviderConfig::Resend { api_key_env } => vec![api_key_env.clone()],
        ProviderConfig::GmailSmtp { .. } => vec![cfg.gmail.app_password_env.clone()],
        ProviderConfig::SesSmtp {
            username_env,
            password_env,
            ..
        } => vec![username_env.clone(), password_env.clone()],
    }
}

fn is_implicit_provider(name: &str, p: &ProviderConfig) -> bool {
    name == GMAIL_PROVIDER
        && matches!(p, ProviderConfig::GmailSmtp { host, port }
            if host == "smtp.gmail.com" && *port == 587)
}

/// TOML of the current identities and providers (secrets excluded: only `*_env` names).
/// Leaves out what the server adds itself (the Gmail provider and identity).
pub fn current_toml(cfg: &Config) -> String {
    let mut o = String::new();
    o.push_str("[gmail]\n");
    o.push_str(&format!("username = {}\n", q(&cfg.gmail.username)));
    if !cfg.gmail.default_identity {
        o.push_str("default_identity = false\n");
    }
    for (name, p) in &cfg.providers {
        if is_implicit_provider(name, p) {
            continue;
        }
        o.push_str(&format!("\n[providers.{name}]\n"));
        match p {
            ProviderConfig::Cloudflare {
                account_id,
                api_token_env,
            } => o.push_str(&format!(
                "type = \"cloudflare\"\naccount_id = {}\napi_token_env = {}\n",
                q(account_id),
                q(api_token_env)
            )),
            ProviderConfig::Resend { api_key_env } => {
                o.push_str(&format!("type = \"resend\"\napi_key_env = {}\n", q(api_key_env)));
            }
            ProviderConfig::GmailSmtp { host, port } => o.push_str(&format!(
                "type = \"gmail_smtp\"\nhost = {}\nport = {port}\n",
                q(host)
            )),
            ProviderConfig::SesSmtp {
                host,
                port,
                username_env,
                password_env,
            } => o.push_str(&format!(
                "type = \"ses_smtp\"\nhost = {}\nport = {port}\nusername_env = {}\npassword_env = {}\n",
                q(host),
                q(username_env),
                q(password_env)
            )),
        }
    }
    let gmail_default = cfg.default_identity().is_some_and(|d| {
        d.provider == GMAIL_PROVIDER && d.email.eq_ignore_ascii_case(cfg.gmail.username.trim())
    });
    for i in &cfg.identities {
        let implicit = i.provider == GMAIL_PROVIDER
            && i.email.eq_ignore_ascii_case(cfg.gmail.username.trim())
            && i.name.is_empty()
            && i.signature.is_none();
        if implicit {
            continue;
        }
        o.push_str(&format!(
            "\n[[identities]]\nemail = {}\n{}provider = {}\n",
            q(&i.email),
            if i.name.is_empty() {
                String::new()
            } else {
                format!("name = {}\n", q(&i.name))
            },
            q(&i.provider)
        ));
        if i.default && !gmail_default {
            o.push_str("default = true\n");
        }
    }
    o
}

const NEW_IDENTITY: &str = "[[identities]]\nemail = \"alias@example.com\"\nname = \"Your Name\"\nprovider = \"gmail\"   # or the name of a [providers.x] block\n# default = true      # make it the default From (also set [gmail] default_identity = false)\n";

const GMAIL_STEPS: &str = "# 1. Gmail → Settings → Accounts → \"Send mail as\" → Add another email address; verify it.\n#    Without this Gmail rewrites From to your login address.\n# 2. Add to config.toml:\n[[identities]]\nemail = \"alias@example.com\"\nname = \"Your Name\"\nprovider = \"gmail\"\n";

const CF_STEPS: &str = "# config.toml\n[providers.cf]\ntype = \"cloudflare\"\naccount_id = \"<cloudflare account id>\"\napi_token_env = \"CF_EMAIL_TOKEN\"\n\n[[identities]]\nemail = \"you@your-domain.com\"\nname = \"Your Name\"\nprovider = \"cf\"\n\n# secret (placeholder, replace locally; never commit it)\nfly secrets set -a kaihuman-email CF_EMAIL_TOKEN='<api token>'\n";

const RESEND_STEPS: &str = "# config.toml\n[providers.resend]\ntype = \"resend\"\napi_key_env = \"RESEND_API_KEY\"\n\n[[identities]]\nemail = \"you@your-domain.com\"\nname = \"Your Name\"\nprovider = \"resend\"\n\n# secret (placeholder, replace locally; never commit it)\nfly secrets set -a kaihuman-email RESEND_API_KEY='<api key>'\n";

const SES_STEPS: &str = "# config.toml\n[providers.ses]\ntype = \"ses_smtp\"\nhost = \"email-smtp.eu-central-1.amazonaws.com\"\nport = 587\nusername_env = \"SES_SMTP_USER\"\npassword_env = \"SES_SMTP_PASS\"\n\n[[identities]]\nemail = \"you@your-domain.com\"\nname = \"Your Name\"\nprovider = \"ses\"\n\n# secrets (placeholders)\nfly secrets set -a kaihuman-email SES_SMTP_USER='<smtp user>' SES_SMTP_PASS='<smtp password>'\n";

const CHANGE_STEPS: &str = "# Change name / provider: edit the [[identities]] block (email is the key).\n# Make another address the default From:\n[gmail]\ndefault_identity = false      # keep your Gmail address listed, but not the default\n# ...and on the identity you want:\n#   default = true\n# Remove: delete its [[identities]] block (and an unused [providers.x] block).\n# The Gmail address itself always stays listed.\n";

const APPLY_STEPS: &str = "# Keep the TOML in a local file (config.toml), then push it as the Fly secret.\n# This restarts the app.\nfly secrets set -a kaihuman-email EMAIL_CONFIG_TOML=\"$(cat config.toml)\"\n\n# Check\nfly secrets list -a kaihuman-email\n\n# Local run\nEMAIL_CONFIG=config.toml cargo run -p email-server\n";

fn code(label: &str, snippet: Option<&str>, text: &str) -> Markup {
    html! {
        div.codeblock {
            div.codehead {
                span.muted.small { (label) }
                button.btn.btn-ghost.copy type="button" data-copy { "Copy" }
            }
            pre data-snippet=[snippet] { code { (text) } }
        }
    }
}

fn yes_no(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

/// Page markup. `with_sig`: addresses with a signature; `env_set`: is this env var set.
pub fn view(cfg: &Config, with_sig: &[String], env_set: &dyn Fn(&str) -> bool) -> Markup {
    let def = cfg.default_identity().map(|d| d.email.clone());
    let cur = current_toml(cfg);
    html! {
        section #identities.pane-page {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Sending addresses" }
                    p.muted {
                        "The From addresses this server knows (read-only). Change them in the config, below."
                    }
                }
            }
            h2.idh { "Addresses" }
            ul.idlist {
                @for i in &cfg.identities {
                    @let is_def = def.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(&i.email));
                    @let sig = with_sig.iter().any(|a| a.eq_ignore_ascii_case(&i.email));
                    li.idrow data-addr=(i.email) data-default=(yes_no(is_def)) data-signature=(yes_no(sig)) {
                        div.idmain {
                            strong { (i.email) }
                            @if !i.name.is_empty() { " " span.muted { (i.name) } }
                        }
                        div.idmeta {
                            span.chip.chip-new { (cfg.providers.get(&i.provider).map_or("unknown provider", |p| p.label())) }
                            @if is_def { span.chip { "Default" } }
                            span.chip.chip-new { @if sig { "Signature" } @else { "No signature" } }
                        }
                    }
                }
            }
            p.muted.small { a href="/signatures" hx-get="/signatures" hx-target="#pane" { "Edit signatures" } }

            h2.idh { "Provider secrets" }
            p.muted.small { "Names of the environment variables (Fly secrets) each provider reads. Values are never shown." }
            ul.idlist {
                @for (name, p) in &cfg.providers {
                    @for env in secret_names(cfg, p) {
                        @let on = env_set(&env);
                        li.idrow data-env=(env) data-set=(yes_no(on)) {
                            div.idmain { code { (env) } " " span.muted { (p.label()) " · " (name) } }
                            div.idmeta { span.chip.(if on { "chip-passed" } else { "chip-warn" }) { @if on { "set" } @else { "not set" } } }
                        }
                    }
                }
            }

            h2.idh { "Add or change an address" }
            details.idhow open {
                summary { "Another Gmail address (provider \"gmail\")" }
                (code("config.toml", None, GMAIL_STEPS))
            }
            details.idhow {
                summary { "An address on your own domain: Cloudflare Email" }
                (code("config.toml + secret", None, CF_STEPS))
            }
            details.idhow {
                summary { "An address on your own domain: Resend" }
                (code("config.toml + secret", None, RESEND_STEPS))
            }
            details.idhow {
                summary { "An address on your own domain: Amazon SES" }
                (code("config.toml + secrets", None, SES_STEPS))
            }
            p.muted.small {
                "Own domain: add the SPF, DKIM and DMARC DNS records your provider shows, and verify the domain "
                "there before sending; otherwise mail lands in spam or is rejected."
            }
            details.idhow {
                summary { "Change, make default, or remove" }
                (code("config.toml", None, CHANGE_STEPS))
            }
            details.idhow open {
                summary { "Apply the change" }
                (code("shell", None, APPLY_STEPS))
                p.muted.small { "Then open Compose: the new address shows in the From list with its provider." }
            }

            h2.idh { "Your current config" }
            p.muted.small { "Generated from the running config, secrets excluded (only env var names). A starting point for config.toml." }
            (code("current identities and providers", Some("current"), &cur))
            h2.idh { "Template for a new address" }
            (code("config.toml", Some("template"), NEW_IDENTITY))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: &str = "[gmail]\nusername=\"me@gmail.com\"\ndefault_identity=false\n[providers.r]\ntype=\"resend\"\napi_key_env=\"K\"\n[[identities]]\nemail=\"a@b.com\"\nprovider=\"r\"\n";

    #[test]
    fn snippet_round_trips_and_keeps_opt_out_default() {
        let cfg = Config::from_toml_str(CFG).unwrap();
        let t = current_toml(&cfg);
        assert!(
            t.contains("default_identity = false") && t.contains("default = true"),
            "{t}"
        );
        let back = Config::from_toml_str(&t).unwrap();
        assert_eq!(back.identities, cfg.identities);
        assert_eq!(back.default_identity().unwrap().email, "a@b.com");
    }
}
