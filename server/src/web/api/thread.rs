//! `GET /api/v1/threads/{id}` (never marks read), `GET /messages/{id}/html?images=0|1` and the
//! attachment alias.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use super::conv::{self, ApiError, ApiResult};
use super::model::{Att, Msg, ReplyHint, ThreadDoc};
use crate::db::{attachments, stats, thread_state, threads};
use crate::web::AppState;
use crate::web::compose::reply_identity;
use crate::web::routes::{fill_sender_counts, my_addrs, row_meta};
use crate::web::templates::{self, trackers};

pub async fn thread(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<axum::Json<ThreadDoc>> {
    let me = my_addrs(&s);
    let me2 = me.clone();
    let (doc, msgs) =
        s.db.call(move |c| {
            let Some(t) = threads::get_thread(c, id)? else {
                return Ok(None);
            };
            let msgs = threads::thread_messages(c, id)?;
            let mut rows = vec![(t.clone(), row_meta(c, &me2, id)?)];
            fill_sender_counts(c, &me2, &mut rows)?;
            let thread = conv::thread(c, &rows[0].0, &rows[0].1, None)?;
            let sent = thread_state::sent_ids(c, &me2, &msgs)?;
            let ids: Vec<i64> = msgs
                .iter()
                .filter(|m| m.has_attachments)
                .map(|m| m.gm_msgid)
                .collect();
            let atts = attachments::for_messages(c, &ids)?;
            stats::ensure(c, &me2)?;
            let mut bulk = std::collections::HashMap::new();
            for m in &msgs {
                let a = m.from_addr.to_lowercase();
                bulk.entry(a.clone()).or_insert_with(|| {
                    c.query_row("SELECT bulk FROM sender_stats WHERE addr = ?1", [&a], |r| {
                        r.get::<_, i64>(0)
                    })
                    .map(|v| v != 0)
                    .unwrap_or(false)
                });
            }
            let counts = crate::db::sender_counts::counts(
                c,
                &msgs
                    .iter()
                    .map(|m| m.from_addr.as_str())
                    .collect::<Vec<_>>(),
            )?;
            let messages: Vec<Msg> =
                msgs.iter()
                    .map(|m| {
                        let a = m.from_addr.to_lowercase();
                        let html = m
                            .body_html_clean
                            .as_deref()
                            .filter(|h| !h.trim().is_empty());
                        Msg {
                            id: m.gm_msgid.to_string(),
                            from: conv::who(
                                &m.from_name,
                                &m.from_addr,
                                sent.contains(&m.gm_msgid),
                                counts.get(&a).copied().unwrap_or(0),
                            ),
                            to: m.to_addrs.clone(),
                            cc: m.cc_addrs.clone(),
                            at: m.received_at,
                            read: m.is_read,
                            text: m.body_text.clone(),
                            has_html: html.is_some(),
                            show_html: html.is_some() && bulk.get(&a).copied().unwrap_or(false),
                            blocked_images: html.is_some_and(templates::has_blocked_images),
                            trackers: html.map(trackers::find).unwrap_or_default(),
                            attachments: atts
                                .get(&m.gm_msgid)
                                .map(|v| {
                                    v.iter()
                                        .map(|a| Att {
                                            n: a.idx as i64,
                                            name: a.filename.clone(),
                                            kind: a.content_type.clone().unwrap_or_else(|| {
                                                "application/octet-stream".into()
                                            }),
                                            size: a.size.map(|x| x as i64),
                                        })
                                        .collect()
                                })
                                .unwrap_or_default(),
                        }
                    })
                    .collect();
            Ok(Some((thread, messages, msgs)))
        })
        .await?
        .map(|(t, m, raw)| ((t, m), raw))
        .ok_or_else(|| ApiError::not_found("thread not found"))?;
    let (thread, messages) = doc;
    let from = reply_identity(&s, &msgs);
    let is_me = |a: &str| me.iter().any(|m| m.eq_ignore_ascii_case(a));
    let last = msgs
        .iter()
        .rev()
        .find(|m| !is_me(&m.from_addr))
        .or(msgs.last());
    let to: Vec<String> = match last {
        Some(m) if !is_me(&m.from_addr) => vec![m.from_addr.clone()],
        Some(m) => m.to_addrs.clone(),
        None => Vec::new(),
    };
    let cc: Vec<String> = last
        .map(|m| {
            m.to_addrs
                .iter()
                .chain(&m.cc_addrs)
                .filter(|a| !is_me(a) && !to.iter().any(|t| t.eq_ignore_ascii_case(a)))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let subject = {
        let s = thread.subject.trim();
        if s.len() >= 3 && s[..3].eq_ignore_ascii_case("re:") {
            s.to_string()
        } else {
            format!("Re: {s}")
        }
    };
    Ok(axum::Json(ThreadDoc {
        thread,
        messages,
        reply: ReplyHint {
            from,
            to,
            cc,
            subject,
        },
    }))
}

#[derive(Deserialize, Default)]
pub struct HtmlQuery {
    #[serde(default)]
    images: String,
}

/// The web's frame document for one message. `images=1` loads remote images (the document's
/// CSP then allows `https:` images); tracking pixels stay removed either way.
pub async fn html(
    State(s): State<AppState>,
    Path(gm_msgid): Path<i64>,
    Query(q): Query<HtmlQuery>,
) -> ApiResult<Response> {
    let h: Option<Option<String>> =
        s.db.call(move |c| {
            use rusqlite::OptionalExtension;
            Ok(c.query_row(
                "SELECT body_html_clean FROM messages WHERE gm_msgid = ?1",
                [gm_msgid],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?)
        })
        .await?;
    let h = h.ok_or_else(|| ApiError::not_found("message not found"))?;
    let h = h
        .filter(|h| !h.trim().is_empty())
        .ok_or_else(|| ApiError::not_found("message has no html"))?;
    let mut doc = templates::message_doc(&h, gm_msgid);
    let csp = "default-src 'none'; img-src data: 'self'; style-src 'unsafe-inline'";
    if q.images == "1" {
        doc = unblock(&doc).replace(
            csp,
            "default-src 'none'; img-src data: https: 'self'; style-src 'unsafe-inline'",
        );
    }
    let mut res = (StatusCode::OK, doc).into_response();
    let hd = res.headers_mut();
    hd.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    hd.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(if q.images == "1" {
            "default-src 'none'; img-src data: https: 'self'; style-src 'unsafe-inline'; sandbox"
        } else {
            "default-src 'none'; img-src data: 'self'; style-src 'unsafe-inline'; sandbox"
        }),
    );
    hd.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    hd.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(res)
}

/// Value of `name="..."` inside one tag.
fn attr<'a>(tag: &'a str, name: &str) -> Option<(usize, usize, &'a str)> {
    let pat = format!(" {name}=\"");
    let i = tag.find(&pat)?;
    let v = i + pat.len();
    let len = tag[v..].find('"')?;
    Some((i, v + len + 1, &tag[v..v + len]))
}

/// Blocked images loaded: in every `<img>` an https `data-src` becomes `src` (replacing the
/// placeholder). Other tags are left alone.
fn unblock(doc: &str) -> String {
    let mut out = String::with_capacity(doc.len());
    let mut rest = doc;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let end = tail.find('>').map_or(tail.len(), |i| i + 1);
        let mut tag = tail[..end].to_string();
        if tag.len() > 4
            && tag[..4].eq_ignore_ascii_case("<img")
            && let Some((a, b, url)) = attr(&tag, "data-src").map(|(a, b, u)| (a, b, u.to_string()))
        {
            tag.replace_range(a..b, "");
            if url.trim().to_ascii_lowercase().starts_with("https://") {
                if let Some((a, b, _)) = attr(&tag, "src") {
                    tag.replace_range(a..b, "");
                }
                tag = tag.replacen("<img", &format!("<img src=\"{}\"", url.trim()), 1);
            }
        }
        out.push_str(&tag);
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::unblock;

    #[test]
    fn unblock_swaps_https_data_src_for_src() {
        let d = r#"<p>x</p><img src="data:x" data-src="https://a.example/i.png" width="9"><img src="data:y" data-src="http://b.example/i.png">"#;
        let o = unblock(d);
        assert!(
            o.contains(r#"<img src="https://a.example/i.png" width="9">"#),
            "{o}"
        );
        assert!(!o.contains("data-src"), "{o}");
        assert!(
            o.contains(r#"src="data:y""#) && !o.contains("b.example"),
            "{o}"
        );
    }
}
