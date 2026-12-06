//! Shared test helpers.

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::Response;
use email_server::web::{self, AppState};

/// `web::router` behind a layer that plays the browser: requests without a
/// `Sec-Fetch-Site` header get `same-origin` (the request guard, `web/guard.rs`, refuses
/// non-GET requests with neither that header nor a matching `Origin`). Tests that
/// exercise the guard set the header themselves.
pub fn router(state: AppState) -> Router {
    web::router(state).layer(middleware::from_fn(same_origin))
}

async fn same_origin(mut req: Request, next: Next) -> Response {
    if !req.headers().contains_key("sec-fetch-site") {
        req.headers_mut()
            .insert("sec-fetch-site", "same-origin".parse().unwrap());
    }
    next.run(req).await
}
