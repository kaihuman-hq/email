//! Markup shared by the auth pages (`/login`, `/security`, `/auth/enrol`; pages in A7/A8).

use maud::{DOCTYPE, Markup, html};

/// The one error text for every failed login (token, passkey, password): it never says
/// which factor failed.
pub const LOGIN_FAILED: &str = "Login failed";

/// The passkey button script (`web/src/auth.ts`, own vite entry). External module only:
/// CSP `script-src 'self'` forbids inline code.
pub fn auth_script() -> Markup {
    html! { script type="module" src=(super::asset_url("assets/auth.js")) {} }
}

fn head(title: &str) -> Markup {
    html! {
        meta charset="utf-8";
        meta name="viewport" content="width=device-width, initial-scale=1";
        meta name="color-scheme" content="light dark";
        title { (title) }
        link rel="icon" href="/favicon.svg" type="image/svg+xml";
        link rel="apple-touch-icon" href="/apple-touch-icon.png";
        link rel="stylesheet" href=(super::asset_url("assets/app.css"));
    }
}

/// What `/login` shows (A8).
pub struct Login<'a> {
    /// The token env var is set: token form on.
    pub token_on: bool,
    /// At least one passkey exists: passkey button (then the password, when one is set).
    pub enrolled: bool,
    /// `?step=password`: the password block is shown open (only with `enrolled`).
    pub password_step: bool,
    /// Name of the break-glass env var (`server.enrol_secret_env`).
    pub enrol_env: &'a str,
    pub error: Option<&'a str>,
}

/// `/login` in four states: (a) token only, (b) passkey + token, (c) passkey only,
/// (d) nothing usable: how to enrol with the break-glass secret. `auth.js` loads only
/// with a passkey button.
pub fn login(m: &Login) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head { (head("Sign in")) }
            body.login {
                main.login-card {
                    h1.brand { img.brand-mark src="/favicon.svg" alt="" width="24" height="24"; "mail" }
                    @if let Some(e) = m.error { p.error role="alert" data-login-error { (e) } }
                    @if m.enrolled {
                        section.login-step data-login="passkey" {
                            p.muted { "Sign in with your passkey." }
                            button.btn.btn-primary type="button" data-auth="login" { "Sign in with passkey" }
                            p.error data-auth-msg hidden {}
                            div data-auth-password hidden[!m.password_step] {
                                form.login-step method="post" action="/auth/password/login" {
                                    label.field {
                                        span { "Password" }
                                        input type="password" name="password" autocomplete="current-password" required autofocus[m.password_step];
                                    }
                                    button.btn.btn-primary type="submit" { "Continue" }
                                }
                            }
                        }
                    }
                    @if m.token_on {
                        form.login-step method="post" action="/login" data-login="token" {
                            p.muted { "Enter your access token to continue." }
                            label.field {
                                span { "Token" }
                                input type="password" name="token" autocomplete="current-password" autofocus[!m.enrolled] required;
                            }
                            button.btn.btn-primary[!m.enrolled] type="submit" { "Sign in with token" }
                        }
                    }
                    @if !m.token_on && !m.enrolled {
                        section.login-step data-login="enrol" {
                            p { "Sign-in is not set up: no access token and no passkey." }
                            p.muted {
                                "Set a one-time enrol secret (this restarts the server):"
                            }
                            pre { code { "fly secrets set " (m.enrol_env) "=$(openssl rand -hex 32)" } }
                            p.muted {
                                "Then, within 15 min of the restart, open "
                                a href="/auth/enrol" { "/auth/enrol" }
                                ", enter the secret, add a passkey and set a password. "
                                "Unset the secret afterwards."
                            }
                        }
                    }
                }
                @if m.enrolled { (auth_script()) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_tag_is_external_module() {
        let s = auth_script().into_string();
        assert!(
            s.starts_with(r#"<script type="module" src="/assets/auth.js"#),
            "{s}"
        );
        assert!(s.ends_with("></script>"), "{s}");
    }
}
