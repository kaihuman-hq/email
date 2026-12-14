//! WP-S4 `signatures` routes (`docs/plans/mobile2-plan.md`, section 3).

use axum::extract::{Path, State};
use axum::routing::{get, put};
use axum::{Json, Router};

use super::super::conv::ApiResult;
use super::model::{Sig, SigIn, SigsOut};
use crate::web::AppState;
use crate::web::signature_routes::{list_core, save_core};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/signatures", get(list))
        .route("/signatures/{addr}", put(save))
}

fn sig(s: crate::db::signatures::Signature) -> Sig {
    Sig {
        addr: s.address,
        markdown: s.body,
        new_mail: s.on_new,
        replies: s.on_reply,
    }
}

async fn list(State(s): State<AppState>) -> ApiResult<Json<SigsOut>> {
    Ok(Json(SigsOut {
        items: list_core(&s).await?.into_iter().map(sig).collect(),
    }))
}

async fn save(
    State(s): State<AppState>,
    Path(addr): Path<String>,
    Json(i): Json<SigIn>,
) -> ApiResult<Json<Sig>> {
    let addr = save_core(&s, &addr, &i.markdown, i.new_mail, i.replies).await?;
    let found = list_core(&s).await?.into_iter().find(|x| x.address == addr);
    Ok(Json(found.map(sig).unwrap_or(Sig {
        addr,
        markdown: i.markdown.trim_end().to_string(),
        new_mail: i.new_mail,
        replies: i.replies,
    })))
}
