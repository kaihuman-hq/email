//! Inbox zero API (zero plan, section 5): `GET /sweep`, `POST /sweep/setup`,
//! `GET /suggestions`, `POST /suggestions/accept|dismiss`. Op `sweep` lives in `actions`.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};

use super::conv::ApiResult;
use crate::db::now_unix;
use crate::web::{AppState, routes as web_routes};
use crate::zero::suggest::Suggestions;
use crate::zero::sweep::{self, Sweep};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/sweep", get(get_sweep))
        .route("/suggestions", get(suggestions))
}

async fn get_sweep(State(s): State<AppState>) -> ApiResult<Json<Sweep>> {
    let me = web_routes::my_addrs(&s);
    let sw =
        s.db.call(move |c| sweep::batches(c, now_unix(), &me))
            .await?;
    Ok(Json(sw))
}

async fn suggestions(State(_s): State<AppState>) -> ApiResult<Json<Suggestions>> {
    Ok(Json(Suggestions::default()))
}
