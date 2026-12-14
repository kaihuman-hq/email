//! WP-S4 `outbox` routes (`docs/plans/mobile2-plan.md`, section 3): lists, send now, discard a
//! failed send, refile, resend prefill. (`DELETE /outbox/{id}` = undo send lives in `send.rs`.)

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};

use super::super::conv::ApiResult;
use super::model::{
    FailedItem, OutboxOut, RefileOut, ResendOut, ScheduledItem, UnfiledItem, Upload,
};
use crate::web::AppState;
use crate::web::compose_extra::{discard_failed_core, failed_rows, rows, send_now_core};
use crate::web::resend_routes::{refile_core, resend_core};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/outbox", get(list))
        .route("/outbox/{id}/send-now", post(send_now))
        .route("/outbox/{id}/discard", post(discard))
        .route("/outbox/{id}/refile", post(refile))
        .route("/outbox/{id}/resend", get(resend))
}

async fn list(State(s): State<AppState>) -> ApiResult<Json<OutboxOut>> {
    let scheduled = rows(&s)
        .await?
        .into_iter()
        .map(|r| ScheduledItem {
            id: r.id,
            to: r.to,
            subject: r.subject,
            send_at: r.send_at,
        })
        .collect();
    let (mut failed, mut unfiled) = (Vec::new(), Vec::new());
    for f in failed_rows(&s).await? {
        if f.not_filed {
            unfiled.push(UnfiledItem {
                id: f.row.id,
                subject: f.row.subject,
                error: Some(f.error).filter(|e| !e.is_empty()),
            });
        } else {
            failed.push(FailedItem {
                id: f.row.id,
                to: f.row.to,
                subject: f.row.subject,
                error: f.error,
                at: f.row.send_at,
            });
        }
    }
    Ok(Json(OutboxOut {
        scheduled,
        failed,
        unfiled,
    }))
}

async fn send_now(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    send_now_core(&s, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn discard(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    discard_failed_core(&s, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn refile(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<RefileOut>> {
    Ok(Json(RefileOut {
        filed: refile_core(&s, id).await?,
    }))
}

async fn resend(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<ResendOut>> {
    let r = resend_core(&s, &id).await?;
    let from = s
        .cfg
        .identity(&r.mail.from)
        .or_else(|| s.cfg.default_identity())
        .map(|i| i.email.clone())
        .unwrap_or_default();
    let reply = r.thread.is_some();
    Ok(Json(ResendOut {
        from,
        to: r.mail.to,
        cc: r.mail.cc,
        bcc: r.mail.bcc,
        subject: r.mail.subject,
        body: r.mail.text,
        thread: r.thread.map(|t| t.to_string()),
        mode: if reply { "reply" } else { "new" }.into(),
        // The failed body already holds the quote.
        quote: if reply { "none" } else { "below" }.into(),
        uploads: r
            .files
            .into_iter()
            .map(|f| Upload {
                id: f.id,
                name: f.filename,
                size: f.size,
                kind: f.content_type,
            })
            .collect(),
        project: Some(r.project).filter(|p| !p.is_empty()),
    }))
}
