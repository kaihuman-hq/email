//! Attachment chips under a message in the thread view.

use maud::{Markup, html};

use super::templates::icon;
use crate::db::attachments::AttachmentRow;

/// Icon name for a file by extension, then by content type.
pub fn icon_kind(filename: &str, content_type: Option<&str>) -> &'static str {
    let ext = filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let ct = content_type.unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "heic" | "svg" | "tif"
        | "tiff" => "image",
        "pdf" => "pdf",
        "zip" | "gz" | "tgz" | "tar" | "7z" | "rar" | "bz2" | "xz" => "archive",
        "xls" | "xlsx" | "ods" | "csv" | "numbers" => "sheet",
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "ppt" | "pptx" | "odp" | "pages" => "doc",
        _ if ct.starts_with("image/") => "image",
        _ if ct == "application/pdf" => "pdf",
        _ if ct.contains("zip") => "archive",
        _ if ct.contains("spreadsheet") || ct.contains("excel") => "sheet",
        _ if ct.contains("word") || ct.starts_with("text/") => "doc",
        _ => "file",
    }
}

/// "1.2 MB" style size.
pub fn human_size(n: u64) -> String {
    const KB: f64 = 1024.0;
    let f = n as f64;
    if f < KB {
        format!("{n} B")
    } else if f < KB * KB {
        format!("{:.0} KB", f / KB)
    } else {
        format!("{:.1} MB", f / (KB * KB))
    }
}

/// Raster images and PDF can open in a tab (`?inline=1`); the server decides again.
fn previewable(a: &AttachmentRow) -> bool {
    matches!(
        super::attachments::serve_type(a.content_type.as_deref().unwrap_or("")).as_str(),
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/bmp"
            | "image/avif"
            | "application/pdf"
    )
}

pub fn attachment_list(gm_msgid: i64, list: &[AttachmentRow]) -> Markup {
    html! {
        ul.attachments aria-label="Attachments" {
            @for a in list {
                @let href = format!("/messages/{gm_msgid}/attachments/{}", a.idx);
                li {
                    a.att href=(href) download=(a.filename) title={"Download " (a.filename)} {
                        (icon(icon_kind(&a.filename, a.content_type.as_deref())))
                        span.att-name { (a.filename) }
                        @if let Some(n) = a.size { span.att-size { (human_size(n)) } }
                    }
                    @if previewable(a) {
                        a.att-preview href={(href) "?inline=1"} target="_blank" rel="noopener noreferrer" { "Preview" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_by_extension_then_type() {
        assert_eq!(icon_kind("a.PDF", None), "pdf");
        assert_eq!(icon_kind("a.xlsx", None), "sheet");
        assert_eq!(icon_kind("a.zip", None), "archive");
        assert_eq!(icon_kind("noext", Some("image/png")), "image");
        assert_eq!(icon_kind("a.bin", Some("application/octet-stream")), "file");
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!(human_size(900), "900 B");
        assert_eq!(human_size(2048), "2 KB");
        assert_eq!(human_size(3 * 1024 * 1024 + 512 * 1024), "3.5 MB");
    }

    #[test]
    fn html_attachment_is_listed_without_preview() {
        let row = |name: &str, ct: &str| AttachmentRow {
            idx: 0,
            filename: name.into(),
            content_type: Some(ct.into()),
            size: Some(10),
        };
        let h = attachment_list(5, &[row("x.html", "text/html")]).into_string();
        assert!(h.contains("/messages/5/attachments/0") && !h.contains("Preview"));
        let p = attachment_list(5, &[row("x.png", "image/png")]).into_string();
        assert!(p.contains("?inline=1"));
    }
}
