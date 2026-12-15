//! WP-S4 `projects` routes (`docs/plans/mobile2-plan.md`, section 3). Logic lives in
//! `web/project_routes.rs` cores; no merge / delete here.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use super::model::{
    ContactsOut, Project, ProjectContactOut, ProjectCreateIn, ProjectOut, ProjectRenameIn,
    ProjectsOut,
};
use crate::db::projects::{self, ProjectSummary};
use crate::web::AppState;
use crate::web::api::conv::{ApiError, ApiResult};
use crate::web::project_routes::{contacts_core, create_core, rename_core};
use crate::web::routes::my_addrs;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects", get(list).post(create))
        .route("/projects/rename", post(rename))
        .route("/projects/contacts", get(contacts))
}

fn project(p: ProjectSummary) -> Project {
    Project {
        name: p.name,
        threads: p.threads,
        unread_threads: p.unread_threads,
        last_at: p.last_at,
        contacts: p.contacts,
        hue: p.hue,
        editable: p.editable,
    }
}

async fn list(State(s): State<AppState>) -> ApiResult<Json<ProjectsOut>> {
    let me = my_addrs(&s);
    let items = s.db.call(move |c| projects::list(c, &me)).await?;
    Ok(Json(ProjectsOut {
        items: items.into_iter().map(project).collect(),
    }))
}

async fn create(
    State(s): State<AppState>,
    Json(i): Json<ProjectCreateIn>,
) -> ApiResult<(StatusCode, Json<ProjectOut>)> {
    let p = create_core(&s, &i.name).await?;
    Ok((
        StatusCode::CREATED,
        Json(ProjectOut {
            project: project(p),
        }),
    ))
}

async fn rename(
    State(s): State<AppState>,
    Json(i): Json<ProjectRenameIn>,
) -> ApiResult<Json<ProjectOut>> {
    let p = rename_core(&s, &i.from, &i.to).await?;
    Ok(Json(ProjectOut {
        project: project(p),
    }))
}

#[derive(Deserialize)]
struct ContactsQuery {
    #[serde(default)]
    p: String,
}

async fn contacts(
    State(s): State<AppState>,
    Query(q): Query<ContactsQuery>,
) -> ApiResult<Json<ContactsOut>> {
    let list = contacts_core(&s, &q.p)
        .await?
        .ok_or_else(|| ApiError::not_found("no such project"))?;
    Ok(Json(ContactsOut {
        items: list
            .into_iter()
            .map(|c| ProjectContactOut {
                addr: c.addr,
                name: c.name,
                sent: c.sent,
                recv: c.recv,
                last_at: c.last_at,
                mine: c.mine,
            })
            .collect(),
    }))
}
