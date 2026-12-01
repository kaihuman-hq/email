//! Export downloads (docs/workflow-api.md): threads as Markdown (zip / combined) and
//! contacts as CSV. Bodies are produced incrementally: one thread (or CSV chunk) per poll.

use std::collections::HashSet;
use std::convert::Infallible;

use axum::body::{Body, Bytes};
use axum::extract::{Query, State};
use axum::http::{HeaderValue, header};
use axum::response::Response;
use axum::routing::get;
use axum::{Form, Router};
use futures::stream;
use serde::Deserialize;

use super::AppState;
use super::error::{AppError, AppResult};
use crate::db::Container;
use crate::db::{threads, workflow as wf};
use crate::export::csv::{self, Kind};
use crate::export::markdown::{file_name, thread_markdown};
use crate::export::zip::ZipWriter;

/// Most threads one export may contain.
pub const MAX_THREADS: usize = 500;
const CSV_CHUNK: usize = 500;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/export/threads", get(export_view).post(export_ids))
        .route("/export/contacts.csv", get(export_contacts))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Zip,
    Combined,
}

fn parse_format(s: &str) -> AppResult<Format> {
    match s {
        "" | "zip" => Ok(Format::Zip),
        "combined" => Ok(Format::Combined),
        _ => Err(AppError::bad("format must be `zip` or `combined`")),
    }
}

/// Comma-separated gm_thrid list, duplicates dropped, order kept.
pub(super) fn parse_ids(raw: &str) -> AppResult<Vec<i64>> {
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for p in raw.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let id: i64 = p
            .parse()
            .map_err(|_| AppError::bad(format!("bad thread id `{p}`")))?;
        if seen.insert(id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

#[derive(Deserialize)]
pub struct IdsForm {
    ids: String,
    #[serde(default)]
    format: String,
}

/// `POST /export/threads`: `ids` = comma-separated gm_thrid list.
async fn export_ids(State(s): State<AppState>, Form(f): Form<IdsForm>) -> AppResult<Response> {
    let format = parse_format(&f.format)?;
    let ids = parse_ids(&f.ids)?;
    threads_response(s, ids, format).await
}

#[derive(Deserialize)]
pub struct ViewQuery {
    /// `container:<name>` | `group:<key>` | `label:<name>` | `needs-action`.
    view: String,
    #[serde(default)]
    format: String,
}

/// `GET /export/threads?view=`: every thread of a list view (same queries as the lists).
async fn export_view(State(s): State<AppState>, Query(q): Query<ViewQuery>) -> AppResult<Response> {
    let format = parse_format(&q.format)?;
    let view = q.view.clone();
    let limit = MAX_THREADS as i64 + 1;
    let ids: Vec<i64> = match view.split_once(':') {
        Some(("container", name)) => {
            let c = Container::ALL
                .into_iter()
                .find(|c| c.as_str() == name)
                .ok_or_else(|| AppError::bad(format!("unknown container `{name}`")))?;
            s.db.call(move |conn| threads::list_container(conn, c, limit, 0))
                .await?
                .into_iter()
                .map(|t| t.gm_thrid)
                .collect()
        }
        Some(("group", key)) => {
            let key = key.to_string();
            s.db.call(move |conn| wf::group_threads(conn, &key, None, limit))
                .await?
                .into_iter()
                .map(|t| t.thread.gm_thrid)
                .collect()
        }
        Some(("label", name)) => {
            let name = name.to_string();
            s.db.call(move |conn| wf::label_threads(conn, &name, limit))
                .await?
                .into_iter()
                .map(|t| t.thread.gm_thrid)
                .collect()
        }
        None if view == "needs-action" => {
            s.db.call(move |conn| wf::needs_action_threads(conn, limit))
                .await?
                .into_iter()
                .map(|t| t.thread.gm_thrid)
                .collect()
        }
        _ => return Err(AppError::bad("unknown view")),
    };
    threads_response(s, ids, format).await
}

fn download(content_type: &'static str, filename: &str, body: Body) -> Response {
    let mut r = Response::new(body);
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

struct ThreadStream {
    s: AppState,
    ids: std::vec::IntoIter<i64>,
    format: Format,
    zip: ZipWriter,
    used: HashSet<String>,
    first: bool,
    done: bool,
}

impl ThreadStream {
    /// Next chunk of the response, `None` once finished.
    async fn next(&mut self) -> Option<Bytes> {
        loop {
            let Some(id) = self.ids.next() else {
                if self.done {
                    return None;
                }
                self.done = true;
                return (self.format == Format::Zip).then(|| Bytes::from(self.zip.finish()));
            };
            let loaded = self
                .s
                .db
                .call(move |c| {
                    Ok(match threads::get_thread(c, id)? {
                        Some(t) => Some((t.subject, threads::thread_messages(c, id)?)),
                        None => None,
                    })
                })
                .await;
            let (subject, msgs) = match loaded {
                Ok(Some(x)) => x,
                Ok(None) => continue,
                Err(e) => {
                    tracing::error!(error = %e, id, "export: load failed");
                    continue;
                }
            };
            let md = thread_markdown(&subject, &msgs);
            return Some(match self.format {
                Format::Combined => {
                    let sep = if std::mem::replace(&mut self.first, false) {
                        ""
                    } else {
                        "\n---\n\n"
                    };
                    Bytes::from(format!("{sep}{md}"))
                }
                Format::Zip => {
                    let mut name = file_name(&subject, id);
                    let mut n = 2;
                    while !self.used.insert(name.clone()) {
                        name =
                            format!("{}-{n}.md", file_name(&subject, id).trim_end_matches(".md"));
                        n += 1;
                    }
                    Bytes::from(self.zip.file(&name, md.as_bytes()))
                }
            });
        }
    }
}

async fn threads_response(s: AppState, ids: Vec<i64>, format: Format) -> AppResult<Response> {
    if ids.is_empty() {
        return Err(AppError::bad("no threads to export"));
    }
    if ids.len() > MAX_THREADS {
        return Err(AppError::bad(format!(
            "too many threads ({}); export at most {MAX_THREADS} at a time",
            ids.len()
        )));
    }
    let st = ThreadStream {
        s,
        ids: ids.into_iter(),
        format,
        zip: ZipWriter::new(),
        used: HashSet::new(),
        first: true,
        done: false,
    };
    let body = Body::from_stream(stream::unfold(st, |mut st| async move {
        st.next().await.map(|b| (Ok::<_, Infallible>(b), st))
    }));
    Ok(match format {
        Format::Zip => download("application/zip", "threads.zip", body),
        Format::Combined => download("text/markdown; charset=utf-8", "threads.md", body),
    })
}

#[derive(Deserialize)]
pub struct ContactsQuery {
    #[serde(default)]
    kind: String,
}

/// `GET /export/contacts.csv?kind=senders|recipients|all`.
async fn export_contacts(
    State(s): State<AppState>,
    Query(q): Query<ContactsQuery>,
) -> AppResult<Response> {
    let kind = Kind::parse(&q.kind)
        .ok_or_else(|| AppError::bad("kind must be `senders`, `recipients` or `all`"))?;
    let own: Vec<String> = s.cfg.identities.iter().map(|i| i.email.clone()).collect();
    let rows = s.db.call(move |c| csv::contacts(c, kind, &own)).await?;
    let chunks = stream::unfold((rows, 0usize), |(rows, i)| async move {
        if i == 0 {
            return Some((Bytes::from(csv::HEADER), (rows, 1)));
        }
        let start = (i - 1) * CSV_CHUNK;
        if start >= rows.len() {
            return None;
        }
        let end = (start + CSV_CHUNK).min(rows.len());
        let text: String = rows[start..end].iter().map(csv::line).collect();
        Some((Bytes::from(text), (rows, i + 1)))
    });
    let name = if q.kind.is_empty() { "all" } else { &q.kind };
    Ok(download(
        "text/csv; charset=utf-8",
        &format!("contacts-{name}.csv"),
        Body::from_stream(futures::StreamExt::map(chunks, Ok::<_, Infallible>)),
    ))
}
