//! Signatures per sending identity: `/signatures` page + JSON, live preview
//! (docs/workflow-api.md, "Signatures"). The composer island swaps the block in the body.

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use maud::{Markup, PreEscaped, html};
use serde::Deserialize;

use super::AppState;
use super::compose_extra::wants_json;
use super::error::{AppError, AppResult};
use super::templates::back_button;
use crate::db::now_unix;
use crate::db::signatures::{self, Signature};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/signatures", get(list).post(save))
        .route("/signatures/preview", post(preview))
}

/// Markdown → HTML fragment, as it will look in the sent mail.
pub fn preview_html(md: &str) -> String {
    crate::sender::render_markdown(&format!("-- \n{md}")).1
}

/// All signatures, one per sending address (shared with `/api/v1`).
pub(crate) async fn list_core(s: &AppState) -> AppResult<Vec<Signature>> {
    let ids = s.cfg.identities.clone();
    Ok(s.db.call(move |c| signatures::list(c, &ids)).await?)
}

/// Save the signature of a configured address (shared with `/api/v1`). Returns the address as
/// configured.
pub(crate) async fn save_core(
    s: &AppState,
    address: &str,
    body: &str,
    on_new: bool,
    on_reply: bool,
) -> AppResult<String> {
    let ident = s
        .cfg
        .identity(address)
        .ok_or_else(|| AppError::bad("unknown sending address"))?;
    signatures::valid_body(body).map_err(AppError::bad)?;
    let (addr, body) = (ident.email.clone(), body.replace("\r\n", "\n"));
    let a2 = addr.clone();
    s.db.call(move |c| signatures::upsert(c, &a2, body.trim_end(), on_new, on_reply, now_unix()))
        .await?;
    Ok(addr)
}

async fn respond(s: &AppState, h: &HeaderMap, changed: bool) -> AppResult<Response> {
    let list = list_core(s).await?;
    let mut r = if wants_json(h) {
        axum::Json(&list).into_response()
    } else {
        page(&list).into_response()
    };
    if changed {
        r.headers_mut()
            .insert("hx-trigger", HeaderValue::from_static("signatures-changed"));
    }
    Ok(r)
}

/// `GET /signatures`: settings page, or `[{"address","name","body","on_new","on_reply"}]`.
async fn list(State(s): State<AppState>, h: HeaderMap) -> AppResult<Response> {
    respond(&s, &h, false).await
}

#[derive(Deserialize)]
struct SigForm {
    address: String,
    #[serde(default)]
    body: String,
    on_new: Option<String>,
    on_reply: Option<String>,
}

/// `POST /signatures` (`address`, `body`, `on_new`, `on_reply`: checkbox present = on).
async fn save(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<SigForm>,
) -> AppResult<Response> {
    save_core(
        &s,
        &f.address,
        &f.body,
        f.on_new.is_some(),
        f.on_reply.is_some(),
    )
    .await?;
    respond(&s, &h, true).await
}

#[derive(Deserialize)]
struct PreviewForm {
    #[serde(default)]
    body: String,
}

/// `POST /signatures/preview` (`body`): rendered HTML for the live preview.
async fn preview(Form(f): Form<PreviewForm>) -> Markup {
    html! { (PreEscaped(preview_html(f.body.trim()))) }
}

fn page(list: &[Signature]) -> Markup {
    html! {
        section #signatures.pane-page {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Signatures" }
                    p.muted {
                        "One per sending address, in Markdown. It is added below your text (above any quoted original) "
                        "and swapped when you change From; edit it in the message if you want."
                    }
                }
            }
            p.muted.small { a href="/identities" hx-get="/identities" hx-target="#pane" { "Sending addresses" } " (which From addresses exist, how to add one)" }
            @for sg in list {
                form.sig-form hx-post="/signatures" hx-target="#pane" hx-swap="innerHTML" data-address=(sg.address) {
                    h2 { (sg.address) @if !sg.name.is_empty() { " " span.muted { (sg.name) } } }
                    input type="hidden" name="address" value=(sg.address);
                    div.sig-edit {
                        textarea name="body" rows="5" maxlength="2048" placeholder="No signature" aria-label={"Signature for " (sg.address)}
                            hx-post="/signatures/preview" hx-trigger="input changed delay:200ms, load"
                            hx-target="next .sig-preview" hx-swap="innerHTML" { (sg.body) }
                        div.sig-preview aria-label="Preview" {}
                    }
                    div.sig-opts {
                        label { input type="checkbox" name="on_new" value="1" checked[sg.on_new]; " New mail" }
                        label { input type="checkbox" name="on_reply" value="1" checked[sg.on_reply]; " Replies" }
                        button.btn.btn-primary type="submit" { "Save" }
                    }
                }
            }
        }
    }
}
