//! Attachment download: `GET /messages/{gm_msgid}/attachments/{n}` (v17 WP-1).
//!
//! The message is re-fetched whole from IMAP (`ImapCommand::FetchRaw`), parsed, and part `n`
//! of `imap::parse::attachments` is served. Active content never runs under our origin:
//! HTML / SVG / XML / JS are sent as `application/octet-stream`, always with `nosniff`
//! and a sandboxing CSP; `?inline=1` only for raster images and PDF.

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::get;
use serde::Deserialize;
use tokio::sync::oneshot;

use super::AppState;
use super::error::{AppError, AppResult};
use crate::imap::{FETCH_NOT_FOUND, FETCH_TOO_LARGE, IMAP_OFFLINE, ImapCommand, parse};

const FETCH_WAIT: Duration = Duration::from_secs(60);
const MAX_NAME_CHARS: usize = 150;
const FALLBACK_TYPE: &str = "application/octet-stream";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/messages/{gm_msgid}/attachments/{n}", get(download))
        .route("/messages/{gm_msgid}/cid/{cid}", get(cid_image))
}

/// Raster types an inline `cid:` image may be served as (never SVG / HTML).
fn cid_type(stored: &str) -> Option<String> {
    let t = serve_type(stored);
    matches!(
        t.as_str(),
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/avif"
            | "image/bmp"
            | "image/x-icon"
            | "image/vnd.microsoft.icon"
    )
    .then_some(t)
}

/// `GET /messages/{gm_msgid}/cid/{cid}`: the inline image a message's `cid:` URL points at.
async fn cid_image(
    State(s): State<AppState>,
    Path((gm_msgid, cid)): Path<(i64, String)>,
) -> AppResult<Response> {
    // Each image fetches its whole message (up to 25 MB): at most two at once on a 256 MB machine.
    static CID_FETCHES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _permit = CID_FETCHES
        .acquire()
        .await
        .map_err(|_| AppError::not_found("inline image not found"))?;
    let raw = fetch_raw(&s, gm_msgid).await?;
    let (meta, bytes) = parse::inline_part(&raw, &cid)
        .ok_or_else(|| AppError::not_found("inline image not found"))?;
    let ctype = cid_type(&meta.content_type)
        .ok_or_else(|| AppError::not_found("inline image not found"))?;
    let mut res = Response::new(Body::from(bytes));
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&ctype).unwrap_or(HeaderValue::from_static(FALLBACK_TYPE)),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'"),
    );
    Ok(res)
}

/// Raw bytes of a stored message, fetched from IMAP (60 s timeout).
pub async fn fetch_raw(s: &AppState, gm_msgid: i64) -> AppResult<Vec<u8>> {
    let (ack, rx) = oneshot::channel();
    s.imap_tx
        .send(ImapCommand::FetchRaw { gm_msgid, ack })
        .await
        .map_err(|_| unavailable("The mail connection is not running."))?;
    match tokio::time::timeout(FETCH_WAIT, rx).await {
        Ok(Ok(Ok(raw))) => Ok(raw),
        Ok(Ok(Err(e))) if e == IMAP_OFFLINE => Err(unavailable(
            "Gmail is not reachable right now, so the attachment cannot be fetched. Try again in a moment.",
        )),
        Ok(Ok(Err(e))) if e == FETCH_TOO_LARGE => Err(AppError(
            StatusCode::PAYLOAD_TOO_LARGE,
            "This message is too large to download here (over 25 MB); open it in Gmail.".into(),
        )),
        Ok(Ok(Err(e))) if e == FETCH_NOT_FOUND => {
            Err(AppError::not_found("message not found in Gmail"))
        }
        Ok(Ok(Err(e))) => {
            tracing::warn!(gm_msgid, error = %e, "attachment fetch failed");
            Err(AppError(
                StatusCode::BAD_GATEWAY,
                "Gmail could not deliver the message.".into(),
            ))
        }
        Ok(Err(_)) => Err(unavailable("The mail connection dropped the request.")),
        Err(_) => Err(AppError(
            StatusCode::GATEWAY_TIMEOUT,
            "Gmail took too long to answer.".into(),
        )),
    }
}

fn unavailable(msg: &str) -> AppError {
    AppError(StatusCode::SERVICE_UNAVAILABLE, msg.into())
}

#[derive(Deserialize)]
pub struct DownloadQuery {
    #[serde(default)]
    inline: String,
}

pub(crate) async fn download(
    State(s): State<AppState>,
    Path((gm_msgid, n)): Path<(i64, usize)>,
    Query(q): Query<DownloadQuery>,
) -> AppResult<Response> {
    let raw = fetch_raw(&s, gm_msgid).await?;
    let (meta, bytes) = parse::attachments(&raw)
        .into_iter()
        .nth(n)
        .ok_or_else(|| AppError::not_found("attachment not found"))?;
    let ctype = serve_type(&meta.content_type);
    let inline = q.inline == "1" && can_inline(&ctype);
    let mut res = Response::new(Body::from(bytes));
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&ctype).unwrap_or(HeaderValue::from_static(FALLBACK_TYPE)),
    );
    if let Ok(v) = HeaderValue::from_str(&content_disposition(inline, &meta.filename)) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    // Chrome's PDF viewer does not render under `sandbox`; the global CSP applies instead.
    if ctype != "application/pdf" {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; default-src 'none'"),
        );
    }
    Ok(res)
}

/// A file name that is safe in a download header and on disk: no path separators, control or
/// bidi characters or quotes, no leading dots, at most 150 characters (extension kept);
/// empty becomes `attachment`.
pub fn safe_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && !is_format_char(*c))
        .map(|c| match c {
            '/' | '\\' | ':' | '"' | '\'' | '<' | '>' | '|' | '*' | '?' => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let chars: Vec<char> = cleaned.chars().collect();
    let out: String = if chars.len() <= MAX_NAME_CHARS {
        cleaned.to_string()
    } else {
        // Keep a short extension at the end.
        let ext_at = cleaned
            .rfind('.')
            .filter(|i| cleaned[*i..].chars().count() <= 12);
        match ext_at {
            Some(i) => {
                let ext: String = cleaned[i..].to_string();
                let keep = MAX_NAME_CHARS - ext.chars().count();
                chars[..keep].iter().collect::<String>() + &ext
            }
            None => chars[..MAX_NAME_CHARS].iter().collect(),
        }
    };
    if out.is_empty() {
        "attachment".into()
    } else {
        out
    }
}

/// Zero-width, bidi and other invisible format characters (spoofing `evil\u{202E}fdp.exe`).
fn is_format_char(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{2069}' | '\u{FEFF}' | '\u{00AD}')
}

/// Content type to serve: the stored one when it is on the safe list, else octet-stream.
pub fn serve_type(stored: &str) -> String {
    let t = stored
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let Some((main, sub)) = t.split_once('/') else {
        return FALLBACK_TYPE.into();
    };
    let token = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_'))
    };
    if !token(main) || !token(sub) {
        return FALLBACK_TYPE.into();
    }
    let safe = match main {
        "image" => sub != "svg+xml" && !sub.contains("xml") && sub != "svg",
        "audio" | "video" => true,
        "text" => sub == "plain",
        "application" => {
            matches!(
                sub,
                "pdf"
                    | "zip"
                    | "msword"
                    | "vnd.ms-excel"
                    | "vnd.ms-powerpoint"
                    | "x-zip-compressed"
            ) || sub.starts_with("vnd.openxmlformats-officedocument.")
                || sub.starts_with("vnd.oasis.opendocument.")
        }
        _ => false,
    };
    if safe { t } else { FALLBACK_TYPE.into() }
}

/// Types the browser may show in a tab: raster images and PDF.
fn can_inline(served: &str) -> bool {
    matches!(
        served,
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/bmp"
            | "image/avif"
            | "application/pdf"
    )
}

/// `Content-Disposition` with an ASCII fallback and an RFC 5987 UTF-8 name.
pub fn content_disposition(inline: bool, name: &str) -> String {
    let safe = safe_filename(name);
    let ascii: String = safe
        .chars()
        .map(|c| {
            if c.is_ascii() && c != '%' && c != '\\' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut enc = String::new();
    for b in safe.bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
            )
        {
            enc.push(b as char);
        } else {
            enc.push_str(&format!("%{b:02X}"));
        }
    }
    let kind = if inline { "inline" } else { "attachment" };
    format!("{kind}; filename=\"{ascii}\"; filename*=UTF-8''{enc}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_blocks_traversal_and_separators() {
        assert_eq!(safe_filename("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_filename("..\\..\\win.ini"), "_.._win.ini");
        assert_eq!(safe_filename("/abs/path.txt"), "_abs_path.txt");
        assert_eq!(safe_filename("..."), "attachment");
        assert_eq!(safe_filename(".hidden"), "hidden");
    }

    #[test]
    fn filename_drops_control_chars_quotes_and_bidi() {
        assert_eq!(
            safe_filename("a\r\nSet-Cookie: x=1.txt"),
            "aSet-Cookie_ x=1.txt"
        );
        assert_eq!(safe_filename("a\"b'c.pdf"), "a_b_c.pdf");
        assert_eq!(safe_filename("evil\u{202E}fdp.exe"), "evilfdp.exe");
        assert_eq!(safe_filename("tab\there\0.txt"), "tabhere.txt");
    }

    #[test]
    fn filename_keeps_unicode_and_handles_empty() {
        assert_eq!(safe_filename("Übersicht 日本.pdf"), "Übersicht 日本.pdf");
        assert_eq!(safe_filename(""), "attachment");
        assert_eq!(safe_filename("  \r\n "), "attachment");
    }

    #[test]
    fn filename_is_capped_and_keeps_the_extension() {
        let long = format!("{}.pdf", "ä".repeat(400));
        let s = safe_filename(&long);
        assert_eq!(s.chars().count(), 150);
        assert!(s.ends_with(".pdf"));
        assert_eq!(safe_filename(&"x".repeat(400)).chars().count(), 150);
    }

    #[test]
    fn disposition_has_ascii_fallback_and_utf8_name() {
        let d = content_disposition(false, "Übersicht 50%.pdf");
        assert_eq!(
            d,
            "attachment; filename=\"_bersicht 50_.pdf\"; filename*=UTF-8''%C3%9Cbersicht%2050%25.pdf"
        );
        assert!(content_disposition(true, "a.png").starts_with("inline;"));
        assert!(!content_disposition(false, "a\r\nb\"c").contains(['\r', '\n']));
    }

    #[test]
    fn active_types_are_never_served_as_themselves() {
        for t in [
            "text/html",
            "image/svg+xml",
            "application/xhtml+xml",
            "text/xml",
            "application/xml",
            "application/javascript",
            "text/javascript",
            "application/x-msdownload",
            "image/svg",
            "not a type",
            "",
        ] {
            assert_eq!(serve_type(t), FALLBACK_TYPE, "{t}");
        }
        for t in [
            "image/png",
            "application/pdf",
            "text/plain",
            "application/zip",
            "audio/mpeg",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ] {
            assert_eq!(serve_type(t), t);
        }
        assert_eq!(serve_type("Image/PNG; name=x"), "image/png");
    }
}
