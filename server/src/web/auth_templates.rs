//! Markup shared by the auth pages (`/login`, `/security`, `/auth/enrol`; pages in A7/A8).

use maud::{DOCTYPE, Markup, html};

/// The one error text for every failed login (token, passkey, password): it never says
/// which factor failed.
pub const LOGIN_FAILED: &str = "Login failed";
/// The one error text for a refused break-glass secret (wrong, used, unset).
pub const ENROL_FAILED: &str = "Enrol failed";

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
        link rel="manifest" href="/manifest.webmanifest";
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
                                "Generate a one-time value, keep it, and set it (this restarts the server):"
                            }
                            pre { code { "openssl rand -hex 32\nfly secrets set " (m.enrol_env) "=<that value>" } }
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

/// Anonymous `/auth/enrol` (A9): the secret form while the window is open (and a secret is
/// set), else a short "closed" text.
pub fn enrol_form(open: bool, enrol_env: &str, error: Option<&str>) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head { (head("Enrol")) }
            body.login {
                main.login-card {
                    h1.brand { img.brand-mark src="/favicon.svg" alt="" width="24" height="24"; "mail" }
                    @if let Some(e) = error { p.error role="alert" { (e) } }
                    @if open {
                        form.login-step method="post" action="/auth/enrol" {
                            p.muted {
                                "Break-glass enrolment. Entering the secret ends every session and "
                                "opens 15 minutes to add a passkey and set a password."
                            }
                            label.field {
                                span { "Enrol secret (" (enrol_env) ")" }
                                input type="password" name="secret" autocomplete="off" autofocus required;
                            }
                            button.btn.btn-primary type="submit" { "Enrol" }
                        }
                    } @else {
                        p data-enrol="closed" {
                            "Enrolment is closed. It is open for 15 min after a server restart while "
                            code { (enrol_env) } " is set."
                        }
                        p { a href="/login" { "Back to sign in" } }
                    }
                }
            }
        }
    }
}

/// What an enrol session sees on `/auth/enrol`.
pub struct EnrolSession {
    pub passkeys: i64,
    pub has_pw: bool,
    /// `(is_error, text)` from the `?ok=` / `?err=` flash.
    pub flash: Option<(bool, &'static str)>,
}

/// `/auth/enrol` with an enrol session: add a passkey, set a password, log out.
pub fn enrol_session(m: &EnrolSession) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head { (head("Enrol")) }
            body.login {
                main.login-card data-enrol="session" {
                    h1.brand { img.brand-mark src="/favicon.svg" alt="" width="24" height="24"; "mail" }
                    p.muted {
                        "Enrolment session (15 min). Every other session has ended. Add a passkey, "
                        "set a password, then log out and sign in with them."
                    }
                    @if let Some((is_err, text)) = m.flash {
                        p.error[is_err] role="status" data-flash { (text) }
                    }
                    section.login-step {
                        p { "Passkeys: " strong data-passkeys { (m.passkeys) } }
                        input type="text" data-auth-name placeholder="Name (optional)" maxlength="64" aria-label="New passkey name";
                        button.btn.btn-primary type="button" data-auth="register" { "Add a passkey" }
                        p.error data-auth-msg hidden {}
                    }
                    form.login-step method="post" action="/auth/password" {
                        p.muted {
                            @if m.has_pw { "A password is set; you can replace it." } @else { "No password set yet." }
                        }
                        label.field { span { "New password (14 characters or more)" }
                            input type="password" name="password" autocomplete="new-password" required; }
                        label.field { span { "Repeat" }
                            input type="password" name="confirm" autocomplete="new-password" required; }
                        button.btn type="submit" { (if m.has_pw { "Change password" } else { "Set password" }) }
                    }
                    form.login-step method="post" action="/logout" {
                        button.btn type="submit" { "Done, log out" }
                    }
                }
                (auth_script())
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
