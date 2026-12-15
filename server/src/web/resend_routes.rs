//! v21 WP-E: "Edit and resend" for a failed send and Retry for a delivered mail that Gmail
//! would not file in Sent (`/outbox/scheduled`, "Send failed").
//!
//! - `GET /outbox/{id}/resend`: compose with the failed row's From / To / Cc / Bcc / Subject /
//!   body and chips of its files (not removable; nothing is copied on open). `resend=<id>`
//!   makes `POST /send` move the failed row's files onto the new mail and drop the failed row
//!   in the same transaction. A failed reply keeps its thread (`quote=none`: the body already
//!   holds the quote).
//! - `POST /outbox/{id}/refile`: reset the APPEND tries; the worker's next pass files it. The
//!   mail is never sent again.

use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderValue;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use maud::{Markup, html};
use rusqlite::OptionalExtension;

use super::error::{AppError, AppResult};
use super::{AppState, templates};
use crate::db::outbox::{self, OutboxStatus};
use crate::db::outbox_attachments::{self, Meta};
use crate::db::projects;
use crate::sender::OutgoingEmail;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/outbox/{id}/resend", get(resend))
        .route("/outbox/{id}/refile", post(refile))
}

/// What the failed row held: the mail, its thread (a failed reply), its files and the project
/// choice (all project names, the pending one).
pub(crate) struct Resend {
    pub mail: OutgoingEmail,
    pub thread: Option<i64>,
    pub files: Vec<Meta>,
    pub projects: Vec<String>,
    pub project: String,
}

/// Read the failed row `id` (shared with `/api/v1`); 404 when it is not a failed send.
pub(crate) async fn resend_core(s: &AppState, id: &str) -> AppResult<Resend> {
    let id2 = id.to_string();
    let found =
        s.db.call(move |c| {
            let Some(row) = outbox::get(c, &id2)?.filter(|r| r.status == OutboxStatus::Failed)
            else {
                return Ok(None);
            };
            let mail: OutgoingEmail = serde_json::from_str(&row.payload_json).unwrap_or_default();
            let thread: Option<i64> = match &mail.in_reply_to {
                Some(m) => c
                    .query_row(
                        "SELECT gm_thrid FROM messages WHERE message_id_header = ?1 LIMIT 1",
                        [m],
                        |r| r.get(0),
                    )
                    .optional()?,
                None => None,
            };
            let files = outbox_attachments::list(c, &id2)?;
            // The failed row's pending project (a deleted project = none).
            let all = projects::names(c)?;
            let pre = projects::pending_for_outbox(c, &id2)?
                .and_then(|l| projects::name_of(&l).map(str::to_string))
                .filter(|n| all.contains(n))
                .unwrap_or_default();
            Ok(Some((mail, thread, files, all, pre)))
        })
        .await?;
    let (mail, thread, files, projects, project) =
        found.ok_or_else(|| AppError::not_found("failed message not found"))?;
    Ok(Resend {
        mail,
        thread,
        files,
        projects,
        project,
    })
}

/// `GET /outbox/{id}/resend`: the compose form, filled from the failed row.
async fn resend(State(s): State<AppState>, Path(id): Path<String>) -> AppResult<Markup> {
    let Resend {
        mail,
        thread,
        files,
        projects: all,
        project: pre,
    } = resend_core(&s, &id).await?;
    let from = s
        .cfg
        .identity(&mail.from)
        .or_else(|| s.cfg.default_identity())
        .map(|i| i.email.clone())
        .unwrap_or_default();
    let (to, cc) = (mail.to.join(", "), mail.cc.join(", "));
    let init = templates::ComposeInit {
        from: &from,
        to: &to,
        cc: &cc,
        subject: &mail.subject,
        thread,
        reply: None,
        fwd_files: &[],
        inline: false,
        draft: "",
        body: "",
        agent: None,
    };
    let form = templates::compose_in(
        &s.cfg.identities,
        &s.cfg.providers,
        &init,
        Some((&all, &pre)),
    )
    .into_string();
    let extra = resend_block(&id, &files, thread.is_some()).into_string();
    fill(&form, &mail.bcc.join(", "), &mail.text, &extra)
        .map(maud::PreEscaped)
        .ok_or_else(|| AppError::bad("compose form changed; cannot fill it"))
}

/// Hidden fields plus the chips of the failed row's files; each can be removed (fix WP-2:
/// `resend_drop`, filled by `islands/attachments.ts`).
fn resend_block(id: &str, files: &[Meta], thread: bool) -> Markup {
    use super::attachment_templates::{human_size, icon_kind};
    html! {
        div.resend-files data-resend {
            input type="hidden" name="resend" value=(id);
            input type="hidden" name="resend_drop" value="";
            @if thread { input type="hidden" name="quote" value="none"; }
            @if !files.is_empty() {
                p.muted.small { "Files of the failed message (sent again):" }
                ul.att-list aria-label="Files of the failed message" {
                    @for f in files {
                        li.att-item data-resend-file=(f.id) data-size=(f.size) {
                            (templates::icon(icon_kind(&f.filename, Some(&f.content_type))))
                            span.att-name { (f.filename) }
                            span.att-size { (human_size(f.size)) }
                            button.att-x type="button" title="Remove"
                                aria-label={ "Remove " (f.filename) } data-resend-remove {
                                (templates::icon("x"))
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Put `bcc` and `body` (escaped) into the rendered compose form and `extra` after the
/// body. `None` when the markup no longer has the expected anchors.
fn fill(form: &str, bcc: &str, body: &str, extra: &str) -> Option<String> {
    const BCC: &str = "name=\"bcc\" type=\"text\"";
    const BODY: &str = "data-island=\"composer\"></textarea>";
    if !form.contains(BCC) || !form.contains(BODY) {
        return None;
    }
    let esc = |v: &str| html! { (v) }.into_string();
    // A textarea drops one leading newline of its content.
    let lead = if body.starts_with('\n') { "\n" } else { "" };
    let out = form.replacen(BCC, &format!("{BCC} value=\"{}\"", esc(bcc)), 1);
    Some(out.replacen(
        BODY,
        &format!(
            "data-island=\"composer\">{lead}{}</textarea>{extra}",
            esc(body)
        ),
        1,
    ))
}

/// Reset the APPEND tries and retry the APPEND now (shared with `/api/v1`). Returns whether
/// the mail is filed afterwards (a slower APPEND keeps running in the background).
pub(crate) async fn refile_core(s: &AppState, id: String) -> AppResult<bool> {
    let id2 = id.clone();
    if !s.db.call(move |c| outbox::refile(c, &id2)).await? {
        return Err(AppError::not_found("message not found"));
    }
    // Retry the APPEND now instead of waiting for the worker's next pass. Wait up to 2.5 s so
    // the answer already shows the row filed; a slower APPEND keeps running in the background.
    let st = s.clone();
    let job = tokio::spawn(async move {
        let now = crate::db::now_unix();
        if let Err(e) =
            crate::sender::worker::retry_unarchived(&st, now, crate::sender::worker::APPEND_TIMEOUT)
                .await
        {
            tracing::warn!(error = %e, "refile: APPEND retry failed");
        }
    });
    let _ = tokio::time::timeout(std::time::Duration::from_millis(2500), job).await;
    let filed =
        s.db.call(move |c| Ok(outbox::get(c, &id)?.map(|r| r.status)))
            .await?
            != Some(OutboxStatus::SentUnarchived);
    Ok(filed)
}

/// `POST /outbox/{id}/refile`: file a delivered mail in Sent again; answers with the
/// refreshed Scheduled page.
async fn refile(State(s): State<AppState>, Path(id): Path<String>) -> AppResult<Response> {
    refile_core(&s, id).await?;
    let mut r = super::compose_extra::scheduled_markup(&s)
        .await?
        .into_response();
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn fill_escapes_and_needs_the_anchors() {
        let form = r#"<input name="bcc" type="text" autocomplete="off"><textarea name="body" data-island="composer"></textarea><div class="attach">"#;
        let out = fill(form, "a@x.example\" onx=\"1", "\n<script>&", "<i>x</i>").unwrap();
        assert!(
            out.contains(r#"value="a@x.example&quot; onx=&quot;1""#),
            "{out}"
        );
        assert!(
            out.contains("data-island=\"composer\">\n\n&lt;script&gt;&amp;</textarea><i>x</i>"),
            "{out}"
        );
        assert!(fill("<form></form>", "", "", "").is_none());
    }
}
