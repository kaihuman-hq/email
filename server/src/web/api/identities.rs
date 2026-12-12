//! `GET /api/v1/identities`: addresses I can send from.

use axum::Json;
use axum::extract::State;

use super::conv::ApiResult;
use super::model::{Identity, IdentityList};
use crate::db::signatures;
use crate::web::AppState;

pub async fn identities(State(s): State<AppState>) -> ApiResult<Json<IdentityList>> {
    let ids = s.cfg.identities.clone();
    let sigs = s.db.call(move |c| signatures::list(c, &ids)).await?;
    let identities = s
        .cfg
        .identities
        .iter()
        .map(|i| Identity {
            addr: i.email.clone(),
            name: i.name.clone(),
            via: s
                .cfg
                .providers
                .get(&i.provider)
                .map_or("", |p| p.label())
                .to_string(),
            default: i.default,
            signature: sigs
                .iter()
                .find(|g| g.address.eq_ignore_ascii_case(&i.email))
                .map(|g| g.body.clone())
                .filter(|b| !b.trim().is_empty()),
        })
        .collect();
    Ok(Json(IdentityList { identities }))
}
