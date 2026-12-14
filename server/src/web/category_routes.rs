//! Sender categories (docs/plans/v14-b-sender-categories.md): `GET /categories` and
//! `POST /categories/set`.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;

use super::error::{AppError, AppResult};
use super::routes::my_addrs;
use super::{AppState, category_templates as tpl};
use crate::db::categories::{self, Category, Filter, is_free_mail};

/// Rows per page (v23 S1: was 300 at once; the rest loads from a `li.cat-more` tail, which a tall
/// screen reaches at once). fix3: 30 (was 100), about one screen: style work on `g c` scales with it.
const LIMIT: usize = 30;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/categories", get(view))
        .route("/categories/set", post(set))
}

/// Query of `GET /categories`; also the echoed fields of the set form.
#[derive(Debug, Default, Deserialize)]
pub struct ViewQuery {
    /// `""` all, `none`, `auto`, `manual` or a category id.
    #[serde(default)]
    pub cat: String,
    #[serde(default)]
    pub q: String,
    /// Rows already shown: a tail request (`li.cat-more`) answers the next rows only.
    #[serde(default)]
    pub offset: usize,
}

impl ViewQuery {
    fn check(&mut self) -> AppResult<()> {
        self.cat = self.cat.trim().to_ascii_lowercase();
        if !matches!(self.cat.as_str(), "" | "none" | "auto" | "manual")
            && self.cat.parse::<Category>().is_err()
        {
            return Err(AppError::bad(format!("unknown filter `{}`", self.cat)));
        }
        Ok(())
    }
}

async fn render(s: &AppState, q: ViewQuery, body_only: bool, oob: bool) -> AppResult<Html<String>> {
    let me = my_addrs(s);
    let f = Filter {
        cat: q.cat.clone(),
        q: q.q.clone(),
    };
    let offset = if body_only || oob { 0 } else { q.offset };
    let (list, more) =
        s.db.call(move |c| categories::list_senders_page(c, &me, &f, offset, LIMIT))
            .await?;
    let next = more.then_some(offset + LIMIT);
    let m = if q.offset > 0 && !body_only {
        tpl::rows(&q, &list, next)
    } else if body_only {
        tpl::body(&q, &list, next, oob)
    } else {
        tpl::page(&q, &list, next)
    };
    Ok(Html(m.into_string()))
}

/// `GET /categories?cat=&q=`. With `HX-Target: cat-body` only the list part is returned.
pub async fn view(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(mut q): Query<ViewQuery>,
) -> AppResult<Response> {
    q.check()?;
    let body_only = h.get("hx-target").is_some_and(|v| v == "cat-body");
    Ok(render(&s, q, body_only, false).await?.into_response())
}

/// `POST /categories/set`: repeated `pattern` (address or `@domain`), `category` = id or
/// `clear`; `cat` and `q` are echoed so the view keeps its filter. Returns the list part
/// (plus the filter bar as an out-of-band swap) and triggers `mail-changed`.
pub async fn set(
    State(s): State<AppState>,
    Form(fields): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let field = |k: &str| {
        fields
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.trim())
            .unwrap_or("")
    };
    let mut patterns: Vec<String> = Vec::new();
    for (_, v) in fields.iter().filter(|(n, _)| n == "pattern") {
        patterns
            .push(categories::normalize_pattern(v).ok_or_else(|| AppError::bad("empty pattern"))?);
    }
    patterns.sort_unstable();
    patterns.dedup();
    if patterns.is_empty() {
        return Err(AppError::bad("no sender selected"));
    }
    set_core(&s, patterns, field("category")).await?;
    let mut q = ViewQuery {
        cat: field("cat").into(),
        q: field("q").into(),
        offset: 0,
    };
    q.check()?;
    let mut r = render(&s, q, true, true).await?.into_response();
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    Ok(r)
}

/// Store (`category` = id) or clear (`clear`) the manual category of normalized patterns.
pub(crate) async fn set_core(s: &AppState, patterns: Vec<String>, category: &str) -> AppResult<()> {
    let cat = category.trim().to_ascii_lowercase();
    if cat == "clear" {
        s.db.call(move |c| categories::clear(c, &patterns)).await?;
        return Ok(());
    }
    let cat: Category = cat.parse().map_err(AppError::bad)?;
    if let Some(p) = patterns
        .iter()
        .find(|p| p.starts_with('@') && is_free_mail(&p[1..]))
    {
        return Err(AppError::bad(format!(
            "`{p}` is a free-mail domain: set single addresses"
        )));
    }
    s.db.call(move |c| categories::set(c, &patterns, cat))
        .await?;
    Ok(())
}
