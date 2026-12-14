//! `/security` "Phones" card (mobile WP-S2): paired devices with Revoke, and "Add a phone"
//! (an 8-character pairing code, 10 minutes, single use; `db::devices`). Both changes need
//! the step-up window, like passkey changes. The code is rendered once, in the answer to the
//! POST that made it (as text, as a QR code of the `kmail://pair?s=..&c=..` link, and as that
//! link; `no-store`): it is stored only hashed and never put in a URL the server serves.

use axum::extract::{Extension, Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use maud::{Markup, html};

use super::{Flash, Model, render, to, utc};
use crate::db::{self, devices};
use crate::web::AppState;
use crate::web::session::Current;
use crate::web::templates::icon;

/// A pairing code made by this request.
pub(in crate::web) struct Shown {
    pub code: String,
    pub expires: i64,
}

/// `POST /security/devices/pair`: step-up needed; a new code voids any older one.
pub(super) async fn pair(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
) -> Response {
    let now = db::now_unix();
    if cur.stepup_until <= now {
        return to("err", "stepup");
    }
    let made = s.db.call(move |c| devices::new_pair_code(c, now)).await;
    let shown = match made {
        Ok((code, expires)) => Shown { code, expires },
        Err(e) => {
            tracing::warn!(error = %e, "pairing code failed");
            return to("err", "internal");
        }
    };
    tracing::info!("pairing code made");
    let flash = Flash {
        ok: None,
        err: None,
    };
    match render(&s, &cur, &flash, Some(&shown)).await {
        Ok(page) => ([(header::CACHE_CONTROL, "no-store")], page).into_response(),
        Err(e) => e.into_response(),
    }
}

/// `POST /security/devices/{device_id}/revoke`: step-up needed; the row goes, so the token
/// stops working at once.
pub(super) async fn revoke(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    Path(id): Path<String>,
) -> Response {
    if cur.stepup_until <= db::now_unix() {
        return to("err", "stepup");
    }
    match s.db.call(move |c| devices::revoke(c, &id)).await {
        Ok(true) => {
            tracing::info!("device revoked");
            to("ok", "device-revoked")
        }
        Ok(false) => to("err", "device-gone"),
        Err(e) => {
            tracing::warn!(error = %e, "device revoke failed");
            to("err", "internal")
        }
    }
}

/// `ABCD-EFGH`.
fn grouped(code: &str) -> String {
    let (a, b) = code.split_at(code.len() / 2);
    format!("{a}-{b}")
}

/// Push state of a device, one short line.
fn push_line(d: &devices::DeviceRow) -> String {
    let mut out = match (&d.apns_token, &d.last_push_error, d.last_push_at) {
        (None, _, _) => "No notifications".to_owned(),
        (Some(_), Some(e), _) => format!("Notifications failed: {e}"),
        (Some(_), None, Some(t)) => format!("Notifications on · last sent {} UTC", utc(t)),
        (Some(_), None, None) => "Notifications on".to_owned(),
    };
    if d.apns_token.is_some() && d.hide_content {
        out.push_str(" · content hidden");
    }
    out
}

/// Percent-encodes everything but RFC 3986 unreserved characters.
fn urlencode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// `kmail://pair?s=<urlencoded base>&c=<CODE>`: the QR text and the "Open on this phone" link.
fn pair_link(base_url: &str, code: &str) -> String {
    format!(
        "kmail://pair?s={}&c={code}",
        urlencode(base_url.trim_end_matches('/'))
    )
}

fn shown(s: &Shown, base_url: &str) -> Markup {
    let link = pair_link(base_url, &s.code);
    html! {
        div.sec-pair role="status" {
            (super::qr::svg(&link))
            div.sec-main {
                span.muted { "Point the phone's camera at the code, or type this code in the app:" }
                code.sec-code data-pair-code=(s.code) { (grouped(&s.code)) }
                span.muted.sec-expires {
                    span data-expires=(s.expires) { "Valid until " (utc(s.expires)) " UTC" }
                    ", once. Making a new code voids this one."
                }
                div.sec-pair-acts {
                    a.btn.btn-sm href=(link) { (icon("device")) "Open on this phone" }
                    button.btn.btn-sm type="button" data-copy=(link) { "Copy link" }
                }
            }
        }
    }
}

pub(super) fn card(m: &Model) -> Markup {
    html! {
        section.sec-card data-section="phones" {
            (super::card_head("Phones", Some(m.devices.len()), "The mail app on your phone signs in with its own key. \"Revoke all sessions\" leaves phones signed in; remove them here."))
            @if m.devices.is_empty() {
                div.sec-empty { span.sec-ico { (icon("device")) } p { "No phone paired yet." } }
            } @else {
                ul.sec-list {
                    @for d in m.devices {
                        li.sec-row data-device=(d.device_id) {
                            span.sec-ico { (icon("device")) }
                            div.sec-main {
                                strong.sec-name { (d.label) }
                                span.muted { "Paired " (utc(d.created)) " · last seen " (utc(d.last_seen)) " UTC" }
                                span.muted.sec-push.err[d.last_push_error.is_some()] { (push_line(d)) }
                            }
                            div.sec-acts {
                                form method="post" action={"/security/devices/" (d.device_id) "/revoke"} {
                                    button.btn.btn-sm.btn-danger type="submit" title="Sign this phone out" { "Revoke" }
                                }
                            }
                        }
                    }
                }
            }
            @if let Some(s) = m.pair {
                (shown(s, m.base_url))
            }
            form.sec-add method="post" action="/security/devices/pair" {
                div.sec-main {
                    strong { "Add a phone" }
                    span.muted { "Shows a code for 10 minutes. Needs a recent confirmation." }
                }
                button.btn.btn-primary type="submit" { (icon("device")) (if m.pair.is_some() { "New code" } else { "Add a phone" }) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(
        token: Option<&str>,
        err: Option<&str>,
        at: Option<i64>,
        hide: bool,
    ) -> devices::DeviceRow {
        devices::DeviceRow {
            id_hash: "h".into(),
            device_id: "d".into(),
            label: "iPhone".into(),
            created: 0,
            last_seen: 0,
            apns_token: token.map(Into::into),
            apns_env: "production".into(),
            hide_content: hide,
            last_push_error: err.map(Into::into),
            last_push_at: at,
        }
    }

    #[test]
    fn code_grouping_and_push_lines() {
        assert_eq!(grouped("ABCDEFGH"), "ABCD-EFGH");
        assert_eq!(push_line(&dev(None, None, None, true)), "No notifications");
        assert_eq!(
            push_line(&dev(Some("ab"), Some("BadDeviceToken"), Some(5), false)),
            "Notifications failed: BadDeviceToken"
        );
        assert_eq!(
            push_line(&dev(Some("ab"), None, Some(0), true)),
            "Notifications on · last sent 1970-01-01 00:00 UTC · content hidden"
        );
        let s = Shown {
            code: "ABCDEFGH".into(),
            expires: 600,
        };
        let h = shown(&s, "https://mail.test/").into_string();
        assert!(h.contains(r#"data-pair-code="ABCDEFGH">ABCD-EFGH<"#), "{h}");
    }

    #[test]
    fn card_has_qr_link_copy_and_expiry() {
        let s = Shown {
            code: "ABCDEFGH".into(),
            expires: 600,
        };
        let h = shown(&s, "https://mail.test/").into_string();
        let link = "kmail://pair?s=https%3A%2F%2Fmail.test&amp;c=ABCDEFGH";
        assert!(h.contains(r#"<svg class="sec-qr""#), "{h}");
        assert!(h.contains(&format!(r#"href="{link}""#)), "{h}");
        assert!(h.contains(&format!(r#"data-copy="{link}""#)), "{h}");
        assert!(
            h.contains("Open on this phone") && h.contains("Copy link"),
            "{h}"
        );
        assert!(
            h.contains(r#"data-expires="600">Valid until 1970-01-01 00:10 UTC"#),
            "{h}"
        );
        assert_eq!(
            pair_link("https://mail.test/", "ABCDEFGH"),
            "kmail://pair?s=https%3A%2F%2Fmail.test&c=ABCDEFGH"
        );
    }
}
