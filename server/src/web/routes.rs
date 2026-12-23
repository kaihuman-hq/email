//! HTMX fragment endpoints (spec §8), SSE and static assets.

use std::collections::HashMap;
use std::convert::Infallible;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures::{Stream, StreamExt};
use maud::{Markup, html};
use rusqlite::OptionalExtension;
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;

use super::error::{AppError, AppResult};
use super::filter_templates::FilterBar;
use super::{AppState, Assets, UiEvent, templates};
use crate::db::filters::{Filters, ListFilter};
use crate::db::rules::{self, RuleAction};
use crate::db::workflow as wf;
use crate::db::{Container, threads};
use crate::db::{categories, sender_counts};
use crate::imap::ImapCommand;

const PAGE: i64 = 100;

pub async fn healthz(State(state): State<AppState>) -> Response {
    match state
        .db
        .call(|c| Ok(c.query_row("SELECT 1", [], |_| Ok(()))?))
        .await
    {
        Ok(()) => (StatusCode::OK, "ok").into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "unavailable").into_response(),
    }
}

/// App shell HTML: embedded `index.html` (web build) or the maud fallback.
fn shell_html(
    remap: &std::collections::BTreeMap<String, String>,
    kaihuman_app_url: &str,
) -> String {
    // Both shells carry the kaihuman link base, so `p` works without a web build too.
    let html = match Assets::get("index.html") {
        Some(f) => super::stamp_build(
            &super::version_shell_assets(
                &super::help::inject_calendar_keys(&String::from_utf8_lossy(&f.data), remap),
                super::asset_url,
            ),
            super::build_id(),
        ),
        None => templates::shell().into_string(),
    };
    super::stamp_kaihuman(&html, kaihuman_app_url)
}

fn html_response(body: String) -> Response {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], body).into_response()
}

/// `/threads/:id` answers with a fragment or the shell depending on `HX-Request`.
fn vary_hx(mut r: Response) -> Response {
    r.headers_mut()
        .insert(header::VARY, HeaderValue::from_static("HX-Request"));
    r
}

/// The shell depends on the session (key remap): browsers and proxies must not share it.
fn private_shell(mut r: Response) -> Response {
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.append(header::VARY, HeaderValue::from_static("Cookie"));
    r
}

/// `GET /`: the app shell. Identical whatever the mailbox holds (no state oracle).
pub async fn index(State(s): State<AppState>, headers: HeaderMap) -> Response {
    if resume_agent_consent(&s, &headers).await {
        return axum::response::Redirect::to("/oauth/resume").into_response();
    }
    private_shell(html_response(shell_html(
        &key_remap(&s, &headers).await,
        &s.cfg.kaihuman.app_url,
    )))
}

/// A signed-in owner with a pending agent authorize request (cookie set by `/oauth/authorize`)
/// goes on to the consent page: a fixed route, no `next` parameter (agent API plan, r2 D3).
async fn resume_agent_consent(s: &AppState, headers: &HeaderMap) -> bool {
    let base = &s.cfg.server.base_url;
    if !s.cfg.agent.enabled || crate::agent::oauth::req_from_headers(headers, base).is_none() {
        return false;
    }
    let Some(raw) = super::session::from_headers(headers, base).map(str::to_owned) else {
        return false;
    };
    s.db.call(move |c| {
        Ok(super::session::lookup(c, &raw, crate::db::now_unix())?
            .is_some_and(|cur| cur.scope == "full"))
    })
    .await
    .unwrap_or(false)
}

/// The signed-in user's key remap (pref `keymap`) for the help dialog's calendar column. `/` is
/// public, so the shell shows it only to a request with a valid full session; others get defaults.
async fn key_remap(
    s: &AppState,
    headers: &HeaderMap,
) -> std::collections::BTreeMap<String, String> {
    let Some(raw) =
        super::session::from_headers(headers, &s.cfg.server.base_url).map(str::to_owned)
    else {
        return Default::default();
    };
    s.db.call(move |c| {
        let full = super::session::lookup(c, &raw, crate::db::now_unix())?
            .is_some_and(|cur| cur.scope == "full");
        Ok(if full {
            crate::db::prefs::load(c)?.keymap
        } else {
            Default::default()
        })
    })
    .await
    .unwrap_or_default()
}

/// Embedded asset, else the index (client-side fallback, direct navigation only).
pub async fn static_asset(State(s): State<AppState>, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    // A fragment request (htmx) for an unknown path must not get the shell: it would be
    // swapped into the page and nest a second app inside it.
    if headers.contains_key("hx-request") && Assets::get(path).is_none() {
        return vary_hx(StatusCode::NOT_FOUND.into_response());
    }
    match Assets::get(path) {
        Some(file) => {
            // Content-hash ETag: a `no-cache` revalidation of an unchanged file is a 304, not the body.
            let tag: String = file.metadata.sha256_hash()[..12]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let tag = format!("\"{tag}\"");
            let common = [
                (header::ETAG, tag.clone()),
                (
                    header::CACHE_CONTROL,
                    super::asset_cache_control(path).to_string(),
                ),
            ];
            let matched = headers
                .get(header::IF_NONE_MATCH)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.split(',').any(|t| t.trim() == tag || t.trim() == "*"));
            if matched {
                return (StatusCode::NOT_MODIFIED, common).into_response();
            }
            (
                common,
                [(header::CONTENT_TYPE, file.metadata.mimetype().to_string())],
                file.data.into_owned(),
            )
                .into_response()
        }
        None if path.contains('.') => StatusCode::NOT_FOUND.into_response(),
        None => private_shell(vary_hx(html_response(shell_html(
            &key_remap(&s, &headers).await,
            &s.cfg.kaihuman.app_url,
        )))),
    }
}

fn parse_container(s: &str) -> AppResult<Container> {
    s.parse().map_err(AppError::bad)
}

pub async fn sidebar(State(s): State<AppState>) -> AppResult<Markup> {
    let dev_on = s.cfg.dev.enabled;
    let dev_label = s.cfg.dev.label.clone();
    let me_addrs = my_addrs(&s);
    let (counts, needs, labels, dev, todo, parked, projects, sweep) =
        s.db.call(move |c| {
            let mut out = Vec::new();
            for (container, total, unread) in threads::container_counts_unread(c)? {
                out.push(templates::SidebarCount {
                    container,
                    unread,
                    total,
                });
            }
            let needs: i64 = threads::needs_action_count(c)?;
            let dev = if dev_on {
                Some(wf::dev_attention(c)?)
            } else {
                None
            };
            Ok((
                out,
                needs,
                wf::list_labels(c)?
                    .into_iter()
                    .filter(|l| !crate::db::thread_state::is_app_label(&l.name, &dev_label))
                    .collect::<Vec<_>>(),
                dev,
                crate::db::thread_state::todo_counts(c)?,
                crate::db::thread_state::parked_counts(c, crate::db::now_unix())?,
                crate::db::projects::names(c)?.len(),
                super::sweep_count::open_batches(c, crate::db::now_unix(), &me_addrs)?,
            ))
        })
        .await?;
    let me = s.cfg.default_identity();
    let (name, email) = me.map_or(("", s.cfg.gmail.username.as_str()), |i| {
        (i.name.as_str(), i.email.as_str())
    });
    Ok(html! {
        (templates::sidebar(&counts, None, needs, &labels, dev, todo, &parked, projects, sweep))
        (templates::side_account(name, email))
    })
}

/// List-row extras: stack, flag and labels from the workflow tables; the latest sender who is not one of my identities (else
/// the latest sender), message count and whether any message has attachments.
pub(crate) fn row_meta(
    c: &rusqlite::Connection,
    me: &[String],
    gm_thrid: i64,
) -> crate::db::DbResult<templates::RowMeta> {
    let mut stmt = c.prepare_cached(
        "SELECT from_name, from_addr, has_attachments, labels_json, message_id_header
         FROM messages WHERE gm_thrid = ?1 ORDER BY received_at DESC, id DESC",
    )?;
    let raw = stmt
        .query_map([gm_thrid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // (name, addr, attachments, own address, proven mine: X7)
    let mut rows = Vec::with_capacity(raw.len());
    for (name, addr, att, labels, mid) in raw {
        let own = me.iter().any(|m| m.eq_ignore_ascii_case(&addr));
        let labels: Vec<String> = serde_json::from_str(&labels).unwrap_or_default();
        let mine = own && crate::db::thread_state::sent_by_me(c, &labels, &mid)?;
        rows.push((name, addr, att, own, mine));
    }
    let pick = rows.iter().find(|r| !r.4).or(rows.first());
    let info = wf::thread_info(c, gm_thrid)?;
    let projects = info
        .as_ref()
        .map(|i| i.projects.clone())
        .unwrap_or_default();
    let from_name = pick.map(|p| p.0.clone()).unwrap_or_default();
    let from_addr = pick.map(|p| p.1.clone()).unwrap_or_default();
    // Link check: the body is read only for senders that look like a known service.
    let warn = if templates::looks_like_service(&from_name, &from_addr) {
        let body: Option<(String, Option<String>)> = c
            .query_row(
                "SELECT body_text, body_html_clean FROM messages
                 WHERE gm_thrid = ?1 AND from_addr = ?2 ORDER BY received_at DESC, id DESC LIMIT 1",
                rusqlite::params![gm_thrid, from_addr],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (text, html) = body.unwrap_or_default();
        templates::sender_warning(&from_name, &from_addr, html.as_deref(), &text)
    } else {
        None
    };
    Ok(templates::RowMeta {
        from_name,
        from_addr,
        warn,
        messages: rows.len() as i64,
        attachments: rows.iter().any(|r| r.2),
        group: info.as_ref().and_then(|i| i.group.clone()),
        needs_action: info.as_ref().is_some_and(|i| i.needs_action),
        sender_count: 0,
        category: None,
        mine: pick.is_some_and(|p| p.4),
        spoofed: pick.is_some_and(|p| p.3 && !p.4),
        proposed: None,
        gm_thrid,
        invite: None,
        labels: info.map(|i| i.labels).unwrap_or_default(),
        projects,
        kind: None,
    })
}

/// Fill `sender_count` for a page of rows with one aggregate query.
pub(crate) fn fill_sender_counts<T>(
    c: &rusqlite::Connection,
    me: &[String],
    rows: &mut [(T, templates::RowMeta)],
) -> crate::db::DbResult<()> {
    let addrs: Vec<&str> = rows.iter().map(|(_, m)| m.from_addr.as_str()).collect();
    let counts = sender_counts::counts(c, &addrs)?;
    let cats = categories::resolve_many(c, &addrs)?;
    for (_, m) in rows.iter_mut() {
        m.category = cats.get(&m.from_addr.to_lowercase()).copied();
        m.sender_count = counts
            .get(&m.from_addr.to_lowercase())
            .copied()
            .unwrap_or(0);
    }
    fill_invites(c, me, rows)
}

/// Calendar invite of each row's NEWEST message: one query for all threads, one more for the
/// cached Google events with the same UIDs (only when the account is connected).
fn fill_invites<T>(
    c: &rusqlite::Connection,
    me: &[String],
    rows: &mut [(T, templates::RowMeta)],
) -> crate::db::DbResult<()> {
    let thrids: Vec<i64> = rows.iter().map(|(_, m)| m.gm_thrid).collect();
    let found = crate::ics::newest_for_threads(c, &thrids)?;
    if found.is_empty() {
        return Ok(());
    }
    let mut by_thr: HashMap<i64, templates::RowInvite> = HashMap::new();
    for (thrid, msgid, text, rsvp) in found {
        if let Some(i) = crate::ics::parse(&text)
            .and_then(|inv| templates::RowInvite::from_ics(msgid, &inv, rsvp.as_deref(), me))
        {
            by_thr.insert(thrid, i);
        }
    }
    if crate::db::calendar::account_get(c)?.is_some() {
        let uids: Vec<String> = by_thr
            .values()
            .filter(|i| !i.uid.is_empty())
            .map(|i| i.uid.clone())
            .collect();
        let ids = crate::db::calendar::ids_by_uid(c, &uids)?;
        for i in by_thr.values_mut() {
            i.cal_event_id = ids.get(&i.uid).cloned();
        }
    }
    for (_, m) in rows {
        m.invite = by_thr.remove(&m.gm_thrid);
    }
    Ok(())
}

pub(crate) fn my_addrs(s: &AppState) -> Vec<String> {
    s.cfg.identities.iter().map(|i| i.email.clone()).collect()
}

/// `?f=` quick filters of a list view (docs/workflow-api.md, "Quick filters").
#[derive(Deserialize, Default)]
pub struct FilterQuery {
    #[serde(default)]
    pub(super) f: String,
}

/// `?offset=` / `?limit=` of a paged list (v20 D4). `offset` > 0 asks for rows only;
/// `limit` (refresh of a list that grew by scrolling) is the first page's size, at most `MAX_LIMIT`.
/// fix WP-1: `?after=<last_message_at>.<gm_thrid>&n=<rows loaded>` is a keyset tail (rows
/// only, never skips or repeats after own removals or new mail); `?offset=` still works.
#[derive(Deserialize, Default)]
pub struct PagedQuery {
    #[serde(default)]
    pub(super) f: String,
    #[serde(default)]
    pub(super) offset: i64,
    #[serde(default)]
    pub(super) limit: i64,
    #[serde(default)]
    pub(super) after: String,
    #[serde(default)]
    pub(super) n: i64,
    /// Container tails: `messages.id` the first page was read at (`thread_state::container_page_at`).
    #[serde(default)]
    pub(super) asof: Option<i64>,
}

const MAX_LIMIT: i64 = 1000;

/// Where a page starts: `before` = rows loaded ahead of it (for the next tail's `n`),
/// `offset` / `after` = the query start, `tail` = rows only.
#[derive(Debug, Clone, Copy)]
pub(super) struct Win {
    pub before: i64,
    pub offset: i64,
    pub size: i64,
    pub after: Option<crate::db::keyset::Cursor>,
    pub asof: Option<i64>,
    pub tail: bool,
}

impl PagedQuery {
    pub(super) fn win(&self) -> AppResult<Win> {
        let after = if self.after.is_empty() {
            None
        } else {
            Some(
                crate::db::keyset::Cursor::parse(&self.after)
                    .ok_or_else(|| AppError::bad("bad after cursor"))?,
            )
        };
        let offset = self.offset.max(0);
        let tail = offset > 0 || after.is_some();
        let size = if tail {
            PAGE
        } else {
            self.limit.clamp(PAGE, MAX_LIMIT)
        };
        let before = if after.is_some() {
            self.n.max(0) + offset
        } else {
            offset
        };
        Ok(Win {
            before,
            offset,
            size,
            after,
            asof: self.asof,
            tail,
        })
    }

    /// (offset, window size) of an offset-only list (search).
    fn window(&self) -> (i64, i64) {
        let offset = self.offset.max(0);
        let size = if offset == 0 {
            self.limit.clamp(PAGE, MAX_LIMIT)
        } else {
            PAGE
        };
        (offset, size)
    }
}

/// Drop rows before `w.offset` and past the page from a list read with one extra row:
/// (more follow, keyset cursor of the last row kept).
pub(super) fn keyset_window(
    list: &mut Vec<crate::db::workflow::ThreadInfo>,
    w: Win,
) -> (bool, Option<crate::db::keyset::Cursor>) {
    list.drain(..(w.offset as usize).min(list.len()));
    let more = list.len() as i64 > w.size;
    list.truncate(w.size as usize);
    let next = list
        .last()
        .map(|i| crate::db::keyset::Cursor::of(&i.thread));
    (more, next)
}

/// Load the filter context (known senders only when needed) inside a db call.
pub(super) fn list_filter(
    c: &rusqlite::Connection,
    f: &str,
    me: &[String],
) -> crate::db::DbResult<ListFilter> {
    ListFilter::load(c, Filters::parse(f), me, crate::db::now_unix())
}

pub(super) fn bar(base: String, lf: &ListFilter, shown: i64, total: i64) -> FilterBar {
    FilterBar {
        base,
        filters: lf.filters.clone(),
        shown,
        total,
    }
}

pub async fn container(
    State(s): State<AppState>,
    Path(name): Path<String>,
    Query(fq): Query<PagedQuery>,
) -> AppResult<Markup> {
    let c = parse_container(&name)?;
    let w = fq.win()?;
    let total: i64 =
        s.db.call(move |c0| {
            Ok(c0.query_row(
                "SELECT COUNT(*) FROM threads WHERE container = ?1 AND trashed_at IS NULL",
                [c.as_str()],
                |r| r.get(0),
            )?)
        })
        .await?;
    if c == Container::Screener {
        let rows =
            s.db.call(|c0| {
                let mut rows = threads::list_screener(c0, PAGE)?;
                let addrs: Vec<&str> = rows.iter().map(|r| r.from_addr.as_str()).collect();
                let counts = sender_counts::counts(c0, &addrs)?;
                for r in &mut rows {
                    r.sender_count = counts
                        .get(&r.from_addr.to_lowercase())
                        .copied()
                        .unwrap_or(0);
                }
                // Zero plan F5: destination by notice kind / bulk.
                let mut dest = std::collections::HashMap::new();
                for r in &rows {
                    let kind: Option<String> = c0.query_row(
                        "SELECT notice_kind FROM threads WHERE gm_thrid = ?1",
                        [r.thread.gm_thrid],
                        |x| x.get(0),
                    )?;
                    if let Some(d) =
                        crate::triage::suggest_dest(kind.as_deref(), r.thread.suggest_feed)
                    {
                        dest.insert(r.thread.gm_thrid, d);
                    }
                }
                Ok((rows, dest))
            })
            .await?;
        return Ok(templates::screener_list_with(&rows.0, total, &rows.1));
    }
    let me = my_addrs(&s);
    let fparam = fq.f.clone();
    let (rows, proposed, lf, shown, more, next, asof) =
        s.db.call(move |c0| {
            let lf = list_filter(c0, &fq.f, &me)?;
            let shown = if lf.is_empty() {
                total
            } else {
                threads::count_container_filtered(c0, c, &lf)?
            };
            let pg = crate::db::thread_state::container_page_at(
                c0, c, &lf, w.size, w.offset, w.after, w.asof,
            )?;
            let (more, next, asof) = (pg.more, pg.next, pg.asof);
            let rows = pg
                .rows
                .into_iter()
                .map(|t| {
                    let m = row_meta(c0, &me, t.gm_thrid)?;
                    Ok((t, m))
                })
                .collect::<crate::db::DbResult<Vec<_>>>()
                .and_then(|mut rows| {
                    fill_sender_counts(c0, &me, &mut rows)?;
                    Ok(rows)
                })?;
            // v16: proposals leave the list for the "To be deleted" section (first page only).
            let (rows, proposed) = if !w.tail {
                super::proposal_routes::split(c0, &me, c.as_str(), rows)?
            } else {
                (rows, Vec::new())
            };
            Ok((rows, proposed, lf, shown, more, next, asof))
        })
        .await?;
    let base = format!("/containers/{}", c.as_str());
    let page = templates::Page {
        offset: w.before,
        size: w.size,
        more,
        next,
        asof: Some(asof),
    };
    let more = templates::more_tail(&base, &fparam, page);
    if w.tail {
        return Ok(templates::list_page(&rows, c.as_str(), true, more));
    }
    let b = bar(base, &lf, shown, total);
    let tail = super::proposal_routes::section(c.as_str(), &proposed);
    Ok(templates::thread_list_paged(
        c,
        &rows,
        &b,
        tail,
        Some((page, more)),
    ))
}

/// `GET /view/needs-action`: flagged threads across containers.
pub async fn needs_action_view(
    State(s): State<AppState>,
    Query(fq): Query<PagedQuery>,
) -> AppResult<Markup> {
    let w = fq.win()?;
    let fparam = fq.f.clone();
    let me = my_addrs(&s);
    let (rows, lf, shown, total, more, next) =
        s.db.call(move |c| {
            let lf = list_filter(c, &fq.f, &me)?;
            let total = wf::count_needs_action(c, &ListFilter::none())?;
            let shown = if lf.is_empty() {
                total
            } else {
                wf::count_needs_action(c, &lf)?
            };
            let mut list = wf::needs_action_threads_after(c, &lf, w.offset + w.size + 1, w.after)?;
            let (more, next) = keyset_window(&mut list, w);
            let rows = list
                .into_iter()
                .map(|i| {
                    let m = row_meta(c, &me, i.thread.gm_thrid)?;
                    Ok((i.thread, m))
                })
                .collect::<crate::db::DbResult<Vec<_>>>()
                .and_then(|mut rows| {
                    fill_sender_counts(c, &me, &mut rows)?;
                    Ok(rows)
                })?;
            Ok((rows, lf, shown, total, more, next))
        })
        .await?;
    let page = templates::Page {
        offset: w.before,
        size: w.size,
        more,
        next,
        asof: None,
    };
    let more = templates::more_tail("/view/needs-action", &fparam, page);
    if w.tail {
        return Ok(templates::list_page(&rows, "", false, more));
    }
    let b = bar("/view/needs-action".into(), &lf, shown, total);
    Ok(templates::needs_action_list_paged(&rows, &b, (page, more)))
}

#[derive(Deserialize)]
pub struct LabelViewQuery {
    label: String,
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

/// `GET /view/label?label=X`: threads carrying a label.
pub async fn label_view(
    State(s): State<AppState>,
    Query(q): Query<LabelViewQuery>,
) -> AppResult<Markup> {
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
    let name = q.label.clone();
    let f = q.f.clone();
    let (rows, lf, shown, total, more, next) =
        s.db.call(move |c| {
            let lf = list_filter(c, &f, &me)?;
            let total = wf::count_label_threads(c, &name, &ListFilter::none())?;
            let shown = if lf.is_empty() {
                total
            } else {
                wf::count_label_threads(c, &name, &lf)?
            };
            let mut list = wf::label_threads_after(c, &name, &lf, w.offset + w.size + 1, w.after)?;
            let (more, next) = keyset_window(&mut list, w);
            let rows = list
                .into_iter()
                .map(|i| {
                    let m = row_meta(c, &me, i.thread.gm_thrid)?;
                    Ok((i.thread, m))
                })
                .collect::<crate::db::DbResult<Vec<_>>>()
                .and_then(|mut rows| {
                    fill_sender_counts(c, &me, &mut rows)?;
                    Ok(rows)
                })?;
            Ok((rows, lf, shown, total, more, next))
        })
        .await?;
    let base = format!("/view/label?label={}", templates::url_escape(&q.label));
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
    Ok(templates::label_list_paged(
        &q.label,
        &rows,
        &b,
        (page, more),
    ))
}

/// `GET /threads/:id`: HTMX fragment, or (direct navigation, e.g. a kaihuman
/// deep link) the full app shell that loads the thread into the pane.
#[derive(Deserialize)]
pub struct ThreadQuery {
    #[serde(default)]
    preview: String,
    /// `1`: render only (hover prefetch), do not mark read.
    #[serde(default)]
    prefetch: String,
}

pub async fn thread(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<ThreadQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    if !headers.contains_key("hx-request") {
        let t =
            s.db.call(move |c| threads::get_thread(c, id))
                .await?
                .ok_or_else(|| AppError::not_found("thread not found"))?;
        let c = parse_container(&t.container).unwrap_or(Container::NeedsAnswer);
        return Ok(private_shell(vary_hx(html_response(
            templates::deep_link_shell(
                &shell_html(&key_remap(&s, &headers).await, &s.cfg.kaihuman.app_url),
                c,
                id,
            ),
        ))));
    }
    if !q.preview.is_empty() && q.preview != "0" {
        let (t, msgs) =
            s.db.call(move |c| {
                Ok((
                    threads::get_thread(c, id)?,
                    threads::thread_messages(c, id)?,
                ))
            })
            .await?;
        let t = t.ok_or_else(|| AppError::not_found("thread not found"))?;
        return Ok(vary_hx(
            templates::thread_preview(&t, &msgs).into_response(),
        ));
    }
    let me = my_addrs(&s);
    let prefetch = !q.prefetch.is_empty() && q.prefetch != "0";
    let (t, msgs, read_uids, info, sent, atts) =
        s.db.call(move |c| {
            let t = threads::get_thread(c, id)?;
            // Read before marking read: the fold (v20) keeps unread messages open.
            let msgs = threads::thread_messages(c, id)?;
            let read_uids = if t.is_some() && !prefetch {
                threads::mark_thread_read(c, id)?
            } else {
                Vec::new()
            };
            let t = threads::get_thread(c, id)?;
            let sent = crate::db::thread_state::sent_ids(c, &me, &msgs)?;
            let ids: Vec<i64> = msgs
                .iter()
                .filter(|m| m.has_attachments)
                .map(|m| m.gm_msgid)
                .collect();
            let atts = crate::db::attachments::for_messages(c, &ids)?;
            Ok((t, msgs, read_uids, wf::thread_info(c, id)?, sent, atts))
        })
        .await?;
    let t = t.ok_or_else(|| AppError::not_found("thread not found"))?;
    if !read_uids.is_empty() {
        // The open must not fail: the read mark is already committed, so a failed queue insert
        // only leaves Gmail unread (logged by `queue_failed`).
        if let Err(e) = queue_imap(
            &s,
            ImapCommand::SetFlags {
                uids: read_uids,
                add: vec!["\\Seen".into()],
                remove: Vec::new(),
            },
            id,
        ) {
            tracing::warn!(gm_thrid = id, error = %e.1, "read flag not queued on open");
        }
    }
    let from = super::compose::reply_identity(&s, &msgs);
    let page = templates::thread_view(
        &t,
        &msgs,
        &from,
        info.as_ref().map_or(&[], |i| i.labels.as_slice()),
        info.as_ref().is_some_and(|i| i.needs_action),
        &my_addrs(&s),
        &sent,
        &atts,
        info.as_ref().map_or(&[], |i| i.projects.as_slice()),
    )
    .into_string();
    let (inv, st, un) = tokio::join!(
        slot_body(
            super::ai_routes::routes(),
            &s,
            format!("/threads/{id}/invites")
        ),
        slot_body(
            super::state_routes::router(),
            &s,
            format!("/threads/{id}/state")
        ),
        slot_body(
            super::compose_extra::router(),
            &s,
            format!("/threads/{id}/unsubscribe")
        ),
    );
    let page = page
        .replacen("<!--slot:invites-->", &inv, 1)
        .replacen("<!--slot:state-->", &st, 1)
        .replacen("<!--slot:unsub-->", &un, 1);
    Ok(vary_hx(html_response(page)))
}

/// Body of a lazy slot route, called in-process; empty on any failure.
async fn slot_body(r: axum::Router<AppState>, s: &AppState, uri: String) -> String {
    use tower::ServiceExt;
    let Ok(req) = axum::http::Request::get(uri)
        .header("hx-request", "true")
        .body(axum::body::Body::empty())
    else {
        return String::new();
    };
    let Ok(res) = r.with_state(s.clone()).oneshot(req).await;
    if !res.status().is_success() {
        return String::new();
    }
    match axum::body::to_bytes(res.into_body(), 1 << 20).await {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => String::new(),
    }
}

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    gmail: String,
    #[serde(default)]
    f: String,
    /// Old tails (before fix2): a position without a snapshot.
    #[serde(default)]
    offset: i64,
    /// Refresh of a scrolled result list (`more.ts`): first window size, like [`PagedQuery`].
    #[serde(default)]
    limit: i64,
    /// fix2: result snapshot of page 1 (`db::search_snap`) and the position in it.
    #[serde(default)]
    snap: String,
    #[serde(default)]
    n: i64,
}

pub async fn search(
    State(s): State<AppState>,
    Query(p): Query<SearchQuery>,
) -> AppResult<axum::response::Response> {
    use crate::db::search_query;
    use axum::response::IntoResponse;
    if !p.gmail.is_empty() {
        return Ok(super::search_extra::gmail(&s, p.q.trim())
            .await?
            .into_response());
    }
    // Old `?f=` links (v8 quick filters) become operators: the query is the only state.
    let q = if p.f.is_empty() {
        p.q.trim().to_string()
    } else {
        search_query::legacy_filters(&p.q, &p.f)
    };
    let parsed = search_query::parse(&q);
    if parsed.is_empty() {
        return Ok(templates::search_prompt().into_response());
    }
    let me = my_addrs(&s);
    let (offset, size) = PagedQuery {
        f: String::new(),
        offset: if p.snap.is_empty() { p.offset } else { p.n },
        limit: p.limit,
        ..Default::default()
    }
    .window();
    let (hits, has_more, step, suggest, key, stale, fixed) = {
        let parsed = parsed.clone();
        let raw = q.clone();
        let snap = p.snap.clone();
        s.db.call(move |c| {
            let pg = crate::db::search_snap::page(
                c,
                &raw,
                &parsed,
                &me,
                crate::db::now_unix(),
                &snap,
                offset,
                size,
            )?;
            let step = if pg.hits.is_empty() { 1 } else { pg.step };
            let mut rows = pg
                .hits
                .into_iter()
                .map(|h| {
                    let m = row_meta(c, &me, h.thread.gm_thrid)?;
                    Ok((h, m))
                })
                .collect::<crate::db::DbResult<Vec<_>>>()?;
            fill_sender_counts(c, &me, &mut rows)?;
            // v22 WP-C: nothing at all found: offer the nearest index words.
            let suggest = if rows.is_empty() && offset == 0 {
                let pairs = crate::db::search_suggest::did_you_mean(c, &parsed)?;
                (!pairs.is_empty()).then(|| crate::db::search_suggest::corrected(&raw, &pairs))
            } else {
                None
            };
            Ok((rows, pg.more, step, suggest, pg.key, pg.stale, pg.fixed))
        })
        .await?
    };
    if stale {
        // The tail's snapshot is gone: no rows; the client refreshes the whole list.
        return Ok(([("HX-Trigger", "list-stale")], "").into_response());
    }
    // The tail reads on from the snapshot: `n` = position after this window.
    let more = templates::more_tail_url(
        &format!(
            "/search?q={}&snap={key}&n={}",
            templates::url_escape(&q),
            offset + size
        ),
        offset + size,
        has_more,
    );
    let ctx = super::search_templates::Ctx {
        step,
        // Step 5 highlights the words searched instead of the typed ones.
        words: if fixed.is_empty() {
            search_query::highlight_words(&parsed)
        } else {
            search_query::highlight_words(&search_query::parse(
                &crate::db::search_suggest::corrected(&q, &fixed),
            ))
        },
        gmail: None,
        suggest,
        fixed,
    };
    if offset > 0 {
        return Ok(templates::search_page(&hits, more, &ctx.words).into_response());
    }
    Ok(templates::search_results_paged(&q, &parsed, &hits, more, &ctx).into_response())
}

/// Queue a Gmail mutation without waiting: the row goes to `imap_queue` (durable, v20 WP-B),
/// then the worker is woken. An insert failure is a 503 (no channel fallback); a full channel
/// only drops the wake-up. Request / reply commands are sent as before.
pub(super) fn queue_imap(s: &AppState, cmd: ImapCommand, gm_thrid: i64) -> AppResult<()> {
    let cmd = match cmd.durable() {
        Some(op) => {
            s.db.with_conn(|c| crate::db::imap_queue::push_gmail_op(c, op, crate::db::now_unix()))
                .map_err(super::workflow_routes::queue_failed)?;
            ImapCommand::Wake
        }
        None => cmd,
    };
    let wake = matches!(cmd, ImapCommand::Wake);
    if s.imap_tx.try_send(cmd).is_err() && !wake {
        tracing::warn!(
            gm_thrid,
            "imap command not sent (queue full or worker gone)"
        );
    }
    Ok(())
}

/// Move a thread, update SQLite, queue the Gmail label change and notify the UI. The queue rows
/// are stored in the same transaction as the move: a failed insert leaves the thread untouched.
/// Logged to `triage_log` as a key action ([`apply_container_via`] names another `via`).
pub async fn apply_container(
    s: &AppState,
    gm_thrid: i64,
    target: Container,
) -> AppResult<Container> {
    apply_container_via(s, gm_thrid, target, "key").await
}

/// [`apply_container`] with the `triage_log` `via` (`key | bulk | sweep | rule | expire | api`).
pub async fn apply_container_via(
    s: &AppState,
    gm_thrid: i64,
    target: Container,
    via: &'static str,
) -> AppResult<Container> {
    let me = my_addrs(s);
    let prev =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            crate::db::triage_log::record_move(
                &tx,
                gm_thrid,
                target,
                via,
                &me,
                crate::db::now_unix(),
            )?;
            // An explicit move ends a to-do (label removed).
            let todo_ops = crate::db::thread_state::clear_todo_for_move(&tx, gm_thrid)?;
            let prev = threads::set_container(&tx, gm_thrid, target)?;
            let mut ops = crate::db::workflow::merge_ops(todo_ops);
            if let Some(prev) = prev.filter(|p| *p != target) {
                let (add, remove) = crate::imap::sync::thread_move_delta(Some(prev), target);
                let uids = threads::thread_uids(&tx, gm_thrid)?;
                if let Some(op) = (ImapCommand::SetLabels {
                    gm_thrid: Some(gm_thrid),
                    uids,
                    add,
                    remove,
                })
                .durable()
                {
                    ops.push(op);
                }
            }
            if prev.is_some() {
                super::workflow_routes::push_ops(&tx, ops)?;
                tx.commit()?;
            }
            Ok(prev)
        })
        .await
        .map_err(super::workflow_routes::queue_failed)?;
    let prev = prev.ok_or_else(|| AppError::not_found("thread not found"))?;
    let _ = s.imap_tx.try_send(ImapCommand::Wake);
    let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid });
    Ok(prev)
}

fn hx_changed(body: Markup) -> Response {
    let mut r = body.into_response();
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    r
}

/// `POST /screener/decide`: form fields `gm_thrid` (repeatable: bulk), `action`
/// (`allow`/`block`), `target` (allow container, default `needs-answer`),
/// `scope` (`domain` → rule on `@domain`). Saves one rule per sender and routes
/// the chosen threads plus every other screener thread the new rules cover.
pub async fn screener_decide(
    State(s): State<AppState>,
    Form(fields): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let field = |k: &str| {
        fields
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    };
    let action: RuleAction = field("action").parse().map_err(AppError::bad)?;
    let target = match field("target") {
        "" => Container::NeedsAnswer,
        t => parse_container(t)?,
    };
    let domain = field("scope") == "domain";
    let ids: Vec<i64> = fields
        .iter()
        .filter(|(n, _)| n == "gm_thrid")
        .map(|(_, v)| {
            v.parse()
                .map_err(|_| AppError::bad(format!("bad gm_thrid `{v}`")))
        })
        .collect::<AppResult<_>>()?;
    let (moves, n_rules) = screener_decide_core(&s, ids, action, target, domain).await?;
    Ok(hx_changed(templates::note(&format!(
        "{n_rules} rule(s) saved, {} thread(s) moved",
        moves.len()
    ))))
}

/// Save one rule per sender of `ids` and route those threads plus every other screener thread
/// the new rules cover. Returns the moves (thread, new container) and the rule count.
pub(crate) async fn screener_decide_core(
    s: &AppState,
    mut ids: Vec<i64>,
    action: RuleAction,
    target: Container,
    domain: bool,
) -> AppResult<(Vec<(i64, Container)>, usize)> {
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(AppError::bad("no thread selected"));
    }
    let (moves, n_rules) =
        s.db.call(move |c| {
            let mut patterns: Vec<(String, Container)> = Vec::new();
            let mut moves: Vec<(i64, Container)> = Vec::new();
            for id in &ids {
                let Some(m) = threads::latest_message(c, *id)? else {
                    continue;
                };
                let pattern = if domain {
                    rules::domain_pattern(&m.from_addr).unwrap_or(m.from_addr)
                } else {
                    m.from_addr
                };
                let rule = rules::upsert_rule(c, &pattern, action, target)?;
                moves.push((*id, rule.target_container));
                if !patterns.iter().any(|(p, _)| *p == rule.pattern) {
                    patterns.push((rule.pattern, rule.target_container));
                }
            }
            for row in threads::list_screener(c, i64::MAX)? {
                let id = row.thread.gm_thrid;
                if moves.iter().any(|(m, _)| *m == id) {
                    continue;
                }
                if let Some((_, to)) = patterns
                    .iter()
                    .find(|(p, _)| rules::pattern_matches(p, &row.from_addr))
                {
                    moves.push((id, *to));
                }
            }
            Ok((moves, patterns.len()))
        })
        .await?;
    if moves.is_empty() {
        return Err(AppError::not_found("thread not found"));
    }
    for (id, c) in &moves {
        apply_container(s, *id, *c).await?;
    }
    Ok((moves, n_rules))
}

/// `GET /rules`: sender rules management view.
pub async fn rules_view(State(s): State<AppState>) -> AppResult<Markup> {
    let list = s.db.call(|c| rules::list_rules(c)).await?;
    Ok(templates::rules_view(&list))
}

/// `DELETE /rules/:pattern`: remove a rule; returns the refreshed view.
pub async fn delete_rule(
    State(s): State<AppState>,
    Path(pattern): Path<String>,
) -> AppResult<Response> {
    let (deleted, list) =
        s.db.call(move |c| Ok((rules::delete_rule(c, &pattern)?, rules::list_rules(c)?)))
            .await?;
    if !deleted {
        return Err(AppError::not_found("rule not found"));
    }
    Ok(hx_changed(templates::rules_view(&list)))
}

/// How often `/events` re-checks that its session still exists.
const EVENTS_SESSION_CHECK: std::time::Duration = std::time::Duration::from_secs(30);

pub async fn events(
    State(s): State<AppState>,
    cur: Option<axum::extract::Extension<super::session::Current>>,
) -> (
    HeaderMap,
    Sse<impl Stream<Item = Result<Event, Infallible>>>,
) {
    let rx = s.ui_tx.subscribe();
    let hello = serde_json::json!({"type": "hello", "now": crate::db::now_unix()}).to_string();
    let first = futures::stream::once(async move {
        Ok::<_, Infallible>(Event::default().event("hello").data(hello))
    });
    // Re-check the session every 30 s and end the stream once it is gone (logout, revoke,
    // expiry). No session extension (mock mode): no check.
    let check = cur.map(|c| (s.db.clone(), c.0.id_hash));
    let tick = tokio::time::interval_at(
        tokio::time::Instant::now() + EVENTS_SESSION_CHECK,
        EVENTS_SESSION_CHECK,
    );
    let live = futures::stream::unfold((rx, tick, check), |(mut rx, mut tick, check)| async move {
        loop {
            tokio::select! {
                r = rx.recv() => match r {
                    Ok(ev) => {
                        let data = serde_json::to_string(&ev).unwrap_or_default();
                        let ev = Event::default().event(ev.name()).data(data);
                        return Some((Ok(ev), (rx, tick, check)));
                    }
                    // Events were lost: the client reloads everything (contract with WP-C).
                    Err(RecvError::Lagged(_)) => {
                        let ev = Event::default().event("resync").data("{}");
                        return Some((Ok(ev), (rx, tick, check)));
                    }
                    Err(RecvError::Closed) => return None,
                },
                _ = tick.tick(), if check.is_some() => {
                    let Some((db, h)) = check.clone() else { continue };
                    let live = db
                        .call(move |c| crate::db::auth::get_session(c, &h, crate::db::now_unix()))
                        .await;
                    if !matches!(live, Ok(Some(_))) {
                        return None;
                    }
                }
            }
        }
    });
    let stream = first.chain(live);
    let mut h = HeaderMap::new();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache, no-transform"),
    );
    h.insert("x-accel-buffering", HeaderValue::from_static("no"));
    (h, Sse::new(stream).keep_alive(KeepAlive::default()))
}
