//! Inbox zero API (zero plan, section 5): `GET /sweep` (`tzo` ignored: days are UTC), `POST /sweep/setup`,
//! `GET /suggestions`, `POST /suggestions/accept|dismiss`. Op `sweep` lives in `actions`.

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};

use super::conv::ApiResult;
use crate::db::now_unix;
use crate::web::{AppState, routes as web_routes};
use crate::zero::suggest::{self, AcceptIn, AcceptOut, DismissIn, DismissOut, Suggestions};
use crate::zero::sweep::{self, SetupIn, SetupOut, Sweep};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/sweep", get(get_sweep))
        .route("/sweep/setup", post(sweep_setup))
        .route("/suggestions", get(suggestions))
        .route("/suggestions/accept", post(accept))
        .route("/suggestions/dismiss", post(dismiss))
}

async fn get_sweep(State(s): State<AppState>) -> ApiResult<Json<Sweep>> {
    let me = web_routes::my_addrs(&s);
    let sw =
        s.db.call(move |c| sweep::batches(c, now_unix(), &me))
            .await?;
    Ok(Json(sw))
}

async fn sweep_setup(
    State(s): State<AppState>,
    Json(i): Json<SetupIn>,
) -> ApiResult<Json<SetupOut>> {
    Ok(Json(sweep::setup(&s, &i).await?))
}

async fn suggestions(State(s): State<AppState>) -> ApiResult<Json<Suggestions>> {
    let me = web_routes::my_addrs(&s);
    let list =
        s.db.call(move |c| suggest::list(c, now_unix(), &me))
            .await?;
    Ok(Json(list))
}

async fn accept(State(s): State<AppState>, Json(a): Json<AcceptIn>) -> ApiResult<Json<AcceptOut>> {
    Ok(Json(suggest::accept(&s, &a).await?))
}

async fn dismiss(
    State(s): State<AppState>,
    Json(d): Json<DismissIn>,
) -> ApiResult<Json<DismissOut>> {
    let until = suggest::dismiss(&s, &d.key).await?;
    Ok(Json(DismissOut { until }))
}
