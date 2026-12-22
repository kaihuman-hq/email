//! Projects (docs/workflow-api.md, "Projects"; plan `docs/plans/projects-plan.md`): a project is
//! the Gmail label `Projects/<name>`. Pages, list view, people, create / rename / delete and
//! (bulk) assignment. Every change runs in one transaction with its Gmail mirror (an
//! `imap_queue` STORE row or an `imap_jobs` label job); the IMAP worker is woken afterwards.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use maud::Markup;
use serde::{Deserialize, Serialize};

use super::error::{AppError, AppResult};
use super::routes::{PagedQuery, bar, fill_sender_counts, keyset_window, list_filter, my_addrs};
use super::workflow_routes::{bool_field, changed, notify, queue_failed, reply};
use super::{AppState, project_templates as tpl, templates};
use crate::db::project_timeline as timeline;
use crate::db::projects::{self, ProjectContact, ProjectError, ProjectResult, ProjectSummary};
use crate::db::workflow as wf;
use crate::db::{Container, DbResult, now_unix, thread_state, threads};
use crate::imap::ImapCommand;

/// Files per page of the Files tab.
const FILES_PAGE: usize = 100;

/// Most thread events one rename / delete pushes (more: the tabs resync on `mail-changed`).
const NOTIFY_MAX: usize = 200;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/projects", get(page).post(create))
        .route("/projects.json", get(list_json))
        .route("/projects/contacts", get(contacts))
        .route("/projects/rename", post(rename))
        .route("/projects/delete", post(delete))
        .route("/projects/bulk", post(bulk))
        .route("/projects/export.md", get(export_md))
        .route("/view/project", get(view))
        .route("/view/project/files", get(files))
        .route(
            "/threads/{id}/projects",
            get(thread_projects).post(edit_thread_projects),
        )
}

// ---- helpers -----------------------------------------------------------------------------

fn perr(e: ProjectError) -> AppError {
    match e {
        ProjectError::Invalid(m) => AppError::bad(m),
        ProjectError::Exists => AppError(StatusCode::CONFLICT, e.to_string()),
        ProjectError::NotFound => AppError::not_found("no such project"),
        ProjectError::ReadOnly => AppError(StatusCode::CONFLICT, e.to_string()),
        ProjectError::Db(e) => e.into(),
    }
}

/// Database errors escape (`?`), project refusals stay in the inner `Result`.
fn split<T>(r: ProjectResult<T>) -> DbResult<Result<T, ProjectError>> {
    match r {
        Err(ProjectError::Db(e)) => Err(e),
        r => Ok(r),
    }
}

fn wake(s: &AppState) {
    let _ = s.imap_tx.try_send(ImapCommand::Wake);
}

fn thread_ids_with(c: &rusqlite::Connection, label: &str) -> DbResult<Vec<i64>> {
    let mut st = c.prepare_cached(
        "SELECT tl.gm_thrid FROM thread_labels tl JOIN threads t ON t.gm_thrid = tl.gm_thrid
         WHERE tl.label = ?1 AND t.trashed_at IS NULL",
    )?;
    Ok(st
        .query_map([label], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

fn notify_some(s: &AppState, ids: &[i64]) {
    if ids.len() <= NOTIFY_MAX {
        notify(s, ids);
    }
}

// ---- pages and JSON ------------------------------------------------------------------------

#[derive(Deserialize, Default)]
pub struct ProjectQuery {
    #[serde(default)]
    p: String,
}

/// `GET /projects?p=`: the Projects page (first project, or `p`).
pub async fn page(State(s): State<AppState>, Query(q): Query<ProjectQuery>) -> AppResult<Markup> {
    let me = my_addrs(&s);
    let want = q.p.trim().to_lowercase();
    let (all, sel, people, tl, files) =
        s.db.call(move |c| {
            let all = projects::list(c, &me)?;
            let sel = if want.is_empty() {
                (!all.is_empty()).then_some(0)
            } else {
                all.iter().position(|p| p.name.to_lowercase() == want)
            };
            let (people, tl, files) = match sel.and_then(|i| all.get(i)) {
                Some(p) => (
                    projects::contacts(c, &p.label, &me)?,
                    timeline::read(c, &p.label, &me)?,
                    projects::file_count(c, &p.label)?,
                ),
                None => (Vec::new(), Vec::new(), 0),
            };
            Ok((all, sel, people, tl, files))
        })
        .await?;
    if sel.is_none() && !q.p.trim().is_empty() {
        return Err(AppError::not_found("no such project"));
    }
    Ok(tpl::page(&all, sel, &people, &tl, files, now_unix()))
}

/// `GET /projects.json`: `[ProjectSummary]` sorted by name.
pub async fn list_json(State(s): State<AppState>) -> AppResult<Json<Vec<ProjectSummary>>> {
    let me = my_addrs(&s);
    Ok(Json(s.db.call(move |c| projects::list(c, &me)).await?))
}

/// `GET /projects/contacts?p=`: the people of a project (`li.proj-person` items / JSON).
pub async fn contacts(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ProjectQuery>,
) -> AppResult<Response> {
    let list = contacts_core(&s, &q.p)
        .await?
        .ok_or_else(|| AppError::not_found("no such project"))?;
    Ok(reply(&h, &list, |l| tpl::people_items(l)))
}

#[derive(Deserialize)]
pub struct FilesQuery {
    #[serde(default)]
    p: String,
    #[serde(default)]
    offset: usize,
}

/// `GET /view/project/files?p=&offset=`: the project's attachments, newest first, as `li`
/// items; 100 per page with a `li.proj-files-more` tail.
pub async fn files(State(s): State<AppState>, Query(q): Query<FilesQuery>) -> AppResult<Markup> {
    let me = my_addrs(&s);
    let (want, offset) = (q.p, q.offset);
    let found =
        s.db.call(move |c| {
            let Some(name) = projects::find(c, &want)? else {
                return Ok(None);
            };
            let label = projects::label_of(&name);
            let list = projects::files(c, &label, &me, offset, FILES_PAGE + 1)?;
            Ok(Some((name, list)))
        })
        .await?;
    let (name, mut list) = found.ok_or_else(|| AppError::not_found("no such project"))?;
    let next = (list.len() > FILES_PAGE).then_some(offset + FILES_PAGE);
    list.truncate(FILES_PAGE);
    Ok(tpl::file_items(&name, &list, offset, next, now_unix()))
}

#[derive(Deserialize)]
pub struct ViewQuery {
    #[serde(default)]
    p: String,
    #[serde(default)]
    f: String,
    #[serde(default)]
    offset: i64,
    #[serde(default)]
    limit: i64,
    #[serde(default)]
    after: String,
    #[serde(default)]
    n: i64,
}

/// Where a conversation of a project lives: snoozed, to do, sent (all mine), else its container.
fn kind_of(
    c: &rusqlite::Connection,
    t: &threads::ThreadRow,
    m: &templates::RowMeta,
) -> DbResult<&'static str> {
    let st = thread_state::get(c, t.gm_thrid)?;
    Ok(if st.as_ref().is_some_and(|s| s.snoozed_until.is_some()) {
        "snoozed"
    } else if st.as_ref().is_some_and(|s| s.todo) {
        "todo"
    } else if m.mine {
        "sent"
    } else {
        t.container
            .parse::<Container>()
            .map_or("done", Container::as_str)
    })
}

/// `GET /view/project?p=`: the project's conversations from every folder (not stacked), keyset
/// paged like `/view/label`.
pub async fn view(State(s): State<AppState>, Query(q): Query<ViewQuery>) -> AppResult<Markup> {
    let w = PagedQuery {
        f: String::new(),
        offset: q.offset,
        limit: q.limit,
        after: q.after.clone(),
        n: q.n,
        asof: None,
    }
    .win()?;
    let me = my_addrs(&s);
    let want = q.p.clone();
    let f = q.f.clone();
    let found =
        s.db.call(move |c| {
            let Some(name) = projects::find(c, &want)? else {
                return Ok(None);
            };
            let label = projects::label_of(&name);
            let lf = list_filter(c, &f, &me)?;
            let total =
                wf::count_label_threads(c, &label, &crate::db::filters::ListFilter::none())?;
            let shown = if lf.is_empty() {
                total
            } else {
                wf::count_label_threads(c, &label, &lf)?
            };
            let mut list = wf::label_threads_after(c, &label, &lf, w.offset + w.size + 1, w.after)?;
            let (more, next) = keyset_window(&mut list, w);
            let mut rows = list
                .into_iter()
                .map(|i| {
                    let m = super::routes::row_meta(c, &me, i.thread.gm_thrid)?;
                    Ok((i.thread, m))
                })
                .collect::<DbResult<Vec<_>>>()?;
            fill_sender_counts(c, &me, &mut rows)?;
            for (t, m) in &mut rows {
                m.kind = Some(kind_of(c, t, m)?);
            }
            Ok(Some((name, rows, lf, shown, total, more, next)))
        })
        .await?;
    let (name, rows, lf, shown, total, more, next) =
        found.ok_or_else(|| AppError::not_found("no such project"))?;
    let base = format!("/view/project?p={}", templates::url_escape(&name));
    let page = templates::Page {
        offset: w.before,
        size: w.size,
        more,
        next,
        asof: None,
    };
    let more = templates::more_tail(&base, &q.f, page);
    if w.tail {
        return Ok(templates::list_page(&rows, "", false, more));
    }
    let b = bar(base, &lf, shown, total);
    Ok(templates::project_list_paged(
        &name,
        &rows,
        &b,
        (page, more),
    ))
}

/// `GET /projects/export.md?p=`: the project's messages, oldest first, one line each (date,
/// sender, subject, thread link) under a header with the name and export date; a download.
pub async fn export_md(
    State(s): State<AppState>,
    Query(q): Query<ExportQuery>,
) -> AppResult<Response> {
    let want = q.p;
    let found =
        s.db.call(move |c| {
            let Some(name) = projects::find(c, &want)? else {
                return Ok(None);
            };
            let rows = timeline::export_rows(c, &projects::label_of(&name))?;
            Ok(Some((name, rows)))
        })
        .await?;
    let (name, rows) = found.ok_or_else(|| AppError::not_found("no such project"))?;
    let body = crate::export::timeline::render(&name, now_unix(), &s.cfg.server.base_url, &rows);
    let file = format!(
        "{}-timeline-{}.md",
        projects::slug(&name).replace(|c: char| !c.is_alphanumeric() && c != '-', "_"),
        crate::export::timeline::date(now_unix())
    );
    let mut res = Response::new(axum::body::Body::from(body));
    let h = res.headers_mut();
    h.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("text/markdown; charset=utf-8"),
    );
    if let Ok(v) = axum::http::HeaderValue::from_str(&format!("attachment; filename=\"{file}\"")) {
        h.insert(axum::http::header::CONTENT_DISPOSITION, v);
    }
    h.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(res)
}

#[derive(Deserialize)]
pub struct ExportQuery {
    p: String,
}

// ---- create / rename / delete ---------------------------------------------------------------

/// Create a project (shared with `/api/v1/projects`); wakes the IMAP worker.
pub(crate) async fn create_core(s: &AppState, name: &str) -> AppResult<ProjectSummary> {
    let me = my_addrs(s);
    let name = name.to_string();
    let sum =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let r = split(projects::create(&tx, &name, now_unix()))?;
            Ok(match r {
                Ok(name) => {
                    let sum = projects::summary(&tx, &name, &me)?;
                    tx.commit()?;
                    Ok(sum)
                }
                Err(e) => Err(e),
            })
        })
        .await
        .map_err(queue_failed)?
        .map_err(perr)?
        .ok_or_else(|| AppError::not_found("no such project"))?;
    wake(s);
    Ok(sum)
}

/// Rename a project (shared with `/api/v1/projects/rename`).
pub(crate) async fn rename_core(s: &AppState, from: &str, to: &str) -> AppResult<ProjectSummary> {
    let me = my_addrs(s);
    let (from, to) = (from.to_string(), to.to_string());
    let (sum, ids) =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let r = split(projects::rename(&tx, &from, &to, now_unix()))?;
            Ok(match r {
                Ok(name) => {
                    let sum = projects::summary(&tx, &name, &me)?;
                    let ids = thread_ids_with(&tx, &projects::label_of(&name))?;
                    tx.commit()?;
                    Ok((sum, ids))
                }
                Err(e) => Err(e),
            })
        })
        .await
        .map_err(queue_failed)?
        .map_err(perr)?;
    let sum = sum.ok_or_else(|| AppError::not_found("no such project"))?;
    wake(s);
    notify_some(s, &ids);
    Ok(sum)
}

/// People of a project by name (`None` = no such project).
pub(crate) async fn contacts_core(
    s: &AppState,
    name: &str,
) -> AppResult<Option<Vec<ProjectContact>>> {
    let me = my_addrs(s);
    let name = name.to_string();
    Ok(s.db
        .call(move |c| {
            Ok(match projects::find(c, &name)? {
                Some(n) => Some(projects::contacts(c, &projects::label_of(&n), &me)?),
                None => None,
            })
        })
        .await?)
}

#[derive(Deserialize)]
pub struct NameForm {
    name: String,
}

/// `POST /projects` (`name`): 201 `ProjectSummary`; 409 when a label of that name exists.
pub async fn create(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<NameForm>,
) -> AppResult<Response> {
    let sum = create_core(&s, &f.name).await?;
    let mut r = changed(&h, &sum, |p| {
        templates::note(&format!("Project {} created", p.name))
    });
    *r.status_mut() = StatusCode::CREATED;
    Ok(r)
}

#[derive(Deserialize)]
pub struct RenameForm {
    from: String,
    to: String,
}

/// `POST /projects/rename` (`from`, `to`): `ProjectSummary` of the renamed project.
pub async fn rename(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<RenameForm>,
) -> AppResult<Response> {
    let sum = rename_core(&s, &f.from, &f.to).await?;
    Ok(changed(&h, &sum, |p| {
        templates::note(&format!("Project renamed to {}", p.name))
    }))
}

#[derive(Deserialize)]
pub struct DeleteForm {
    name: String,
    #[serde(default)]
    confirm: String,
}

#[derive(Serialize)]
pub struct Deleted {
    deleted: String,
    threads: i64,
}

/// `POST /projects/delete` (`name`, `confirm` = `name`): label gone from every conversation;
/// the mail stays.
pub async fn delete(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<DeleteForm>,
) -> AppResult<Response> {
    if f.confirm.trim() != f.name.trim() {
        return Err(AppError::bad("Type the project name to confirm"));
    }
    let (out, ids) =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let Some(name) = projects::find(&tx, &f.name)? else {
                return Ok(Err(ProjectError::NotFound));
            };
            let ids = thread_ids_with(&tx, &projects::label_of(&name))?;
            let r = split(projects::delete(&tx, &name, now_unix()))?;
            Ok(match r {
                Ok(threads) => {
                    tx.commit()?;
                    Ok((
                        Deleted {
                            deleted: name,
                            threads,
                        },
                        ids,
                    ))
                }
                Err(e) => Err(e),
            })
        })
        .await
        .map_err(queue_failed)?
        .map_err(perr)?;
    wake(&s);
    notify_some(&s, &ids);
    Ok(changed(&h, &out, |d| {
        templates::note(&format!(
            "Project {} deleted ({} conversations)",
            d.deleted, d.threads
        ))
    }))
}

// ---- assign ------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ThreadProjects {
    gm_thrid: i64,
    projects: Vec<String>,
    /// Every project (for the picker).
    available: Vec<String>,
}

async fn load_thread_projects(s: &AppState, id: i64) -> AppResult<ThreadProjects> {
    s.db.call(move |c| {
        if threads::get_thread(c, id)?.is_none() {
            return Ok(None);
        }
        Ok(Some(ThreadProjects {
            gm_thrid: id,
            projects: projects::thread_projects(c, id)?,
            available: projects::names(c)?,
        }))
    })
    .await?
    .ok_or_else(|| AppError::not_found("thread not found"))
}

fn tp_html(t: &ThreadProjects) -> Markup {
    tpl::thread_projects(t.gm_thrid, &t.projects, &t.available)
}

/// `GET /threads/{id}/projects`.
pub async fn thread_projects(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let t = load_thread_projects(&s, id).await?;
    Ok(reply(&h, &t, tp_html))
}

#[derive(Deserialize)]
pub struct ThreadForm {
    project: String,
    /// `add` (default) | `remove`.
    #[serde(default)]
    op: String,
    #[serde(default)]
    create: String,
}

fn parse_op(op: &str) -> AppResult<bool> {
    match op.trim() {
        "" | "add" => Ok(true),
        "remove" => Ok(false),
        o => Err(AppError::bad(format!("unknown op `{o}`"))),
    }
}

/// `POST /threads/{id}/projects` (`project`, `op=add|remove`, `create=1`): the label goes on /
/// off every message of the thread, in Gmail too.
pub async fn edit_thread_projects(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ThreadForm>,
) -> AppResult<Response> {
    let add = parse_op(&f.op)?;
    let create = bool_field(&f.create)? && add;
    s.db.call(move |c| {
        if threads::get_thread(c, id)?.is_none() {
            return Ok(Err(AppError::not_found("thread not found")));
        }
        let tx = c.transaction()?;
        let now = now_unix();
        let name = match split(projects::resolve(&tx, &f.project, create, now))? {
            Ok(n) => n,
            Err(e) => return Ok(Err(perr(e))),
        };
        projects::set_thread(&tx, id, &name, add, now)?;
        tx.commit()?;
        Ok(Ok(()))
    })
    .await
    .map_err(queue_failed)??;
    wake(&s);
    notify(&s, &[id]);
    let t = load_thread_projects(&s, id).await?;
    Ok(changed(&h, &t, tp_html))
}

#[derive(Serialize)]
pub struct BulkOut {
    threads: usize,
    changed: Vec<i64>,
    project: String,
}

/// `POST /projects/bulk` (`project`, `op`, `create`; `ids` repeated, or `group` = stack key
/// (+ `container`), or `view` + `bulk=all` (+ `f`)): the same change for many conversations.
pub async fn bulk(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let get = |k: &str| {
        f.iter()
            .find(|(n, _)| n == k)
            .map_or("", |(_, v)| v.as_str())
            .to_string()
    };
    let add = parse_op(&get("op"))?;
    let create = bool_field(&get("create"))? && add;
    let project = get("project");
    let ids: Vec<i64> = f
        .iter()
        .filter(|(k, _)| k == "ids" || k == "ids[]")
        .flat_map(|(_, v)| v.split(','))
        .filter(|v| !v.trim().is_empty())
        .map(|v| {
            v.trim()
                .parse()
                .map_err(|_| AppError::bad(format!("bad id `{v}`")))
        })
        .collect::<AppResult<_>>()?;
    let group = get("group");
    let view = get("view");
    let container = match get("container").trim() {
        "" => None,
        c => Some(c.parse::<Container>().map_err(AppError::bad)?),
    };
    let source = if !ids.is_empty() {
        Source::Ids(ids)
    } else if !group.is_empty() {
        Source::Group(group, container)
    } else if !view.is_empty() {
        if !bool_field(&get("bulk").replace("all", "1"))? {
            return Err(AppError::bad("view needs bulk=all"));
        }
        match view.parse::<Container>().map_err(AppError::bad)? {
            Container::Screener => {
                return Err(AppError::bad("The Screener has its own decisions"));
            }
            c => Source::View(c, get("f")),
        }
    } else {
        return Err(AppError::bad("give ids, group or view"));
    };
    let me = my_addrs(&s);
    let out =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let now = now_unix();
            let ids = match source {
                Source::Ids(v) => v,
                Source::Group(key, cont) => wf::group_thread_ids(&tx, &key, cont)?,
                Source::View(cont, fq) => {
                    let lf = list_filter(&tx, &fq, &me)?;
                    threads::list_container_filtered(&tx, cont, &lf, i64::MAX, 0)?
                        .into_iter()
                        .map(|t| t.gm_thrid)
                        .collect()
                }
            };
            let name = match split(projects::resolve(&tx, &project, create, now))? {
                Ok(n) => n,
                Err(e) => return Ok(Err(perr(e))),
            };
            let mut done = Vec::new();
            for id in ids {
                if projects::set_thread(&tx, id, &name, add, now)? {
                    done.push(id);
                }
            }
            tx.commit()?;
            Ok(Ok(BulkOut {
                threads: done.len(),
                changed: done,
                project: name,
            }))
        })
        .await
        .map_err(queue_failed)??;
    wake(&s);
    notify_some(&s, &out.changed);
    Ok(changed(&h, &out, |o| {
        templates::note(&format!(
            "{} conversation(s) {} {}",
            o.threads,
            if add { "added to" } else { "removed from" },
            o.project
        ))
    }))
}

enum Source {
    Ids(Vec<i64>),
    Group(String, Option<Container>),
    View(Container, String),
}
