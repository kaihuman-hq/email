//! Markup of delete proposals (v16 WP-B): the "To be deleted" section at the bottom of a
//! container list and the `/view/proposed` page.

use maud::{Markup, html};

use super::templates::{RowMeta, icon, list_items};
use crate::db::delete_log::Learned;
use crate::db::threads::ThreadRow;

const WHY: &str =
    "Mail like this you deleted unread before. Nothing goes until you confirm, and Undo works.";

/// The section; `view` is the container id (or `all` on `/view/proposed`).
pub fn section(view: &str, rows: &[(ThreadRow, RowMeta)], now: i64) -> Markup {
    html! {
        section.proposed data-view=(view) aria-label="To be deleted" {
            header.proposed-head {
                div.proposed-title {
                    span.proposed-icon { (icon("trash")) }
                    h2 { "To be deleted" }
                    span.proposed-n { (rows.len()) }
                }
                p.proposed-why { (WHY) }
                div.proposed-acts {
                    button.btn.btn-ghost.btn-sm.btn-keep-all type="button" data-act="keep-all-proposed" title="Keep every mail in this section" { "Keep all" }
                    button.btn.btn-sm.btn-delete-all type="button" data-act="delete-proposed" title="Delete every mail in this section (Shift D)" {
                        (icon("trash")) "Delete all" kbd { "⇧D" }
                    }
                }
            }
            ul.proposed-list data-container=(view) { (list_items(rows, view, false, now)) }
        }
    }
}

/// `GET /view/proposed`.
pub fn page(rows: &[(ThreadRow, RowMeta)], learned: &[Learned], now: i64) -> Markup {
    html! {
        header.list-head {
            div {
                h1 { "To be deleted" @if !rows.is_empty() { " " span.list-n { (rows.len()) } } }
                p.muted { "Proposals from every list, learned from what you deleted unread. Keep teaches it otherwise." }
            }
        }
        @if rows.is_empty() {
            (super::empty::basic("trash", "Nothing to delete", "Proposals appear once you have deleted similar mail unread a few times."))
        } @else {
            (section("all", rows, now))
        }
        section.learned aria-label="What was learned" {
            h2 { "What was learned" }
            p.muted { "Deletes are counted from the day this was turned on. Forget drops a key's history and any Keep." }
            @if learned.is_empty() {
                p.learned-none { "Nothing yet." }
            } @else {
                ul.learned-list {
                    @for l in learned {
                        li.learned-row data-key=(l.key) {
                            span.k-kind { (l.kind) }
                            span.k-val title=(l.value) { (l.value) }
                            span.k-n { (l.du) " unopened · " (l.dopen) " opened" }
                            span.k-keep { @if l.keeps >= 2 { "Never propose" } @else if l.keeps == 1 { "Paused 30 days" } }
                            button.btn.btn-ghost.btn-sm.k-forget type="button" data-act="forget-key" data-key=(l.key) { "Forget" }
                        }
                    }
                }
            }
        }
    }
}
