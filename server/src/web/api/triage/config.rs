//! `GET /api/v1/config`: what the app needs to offer the triage actions (mobile v2, section 3):
//! the kaihuman link, whether a calendar is there, the notification scope, sender categories,
//! the "Delete in…" presets and the user labels (as the web sidebar lists them).

use axum::Json;
use axum::extract::State;

use crate::calendar::Source;
use crate::db::categories::Category;
use crate::db::{thread_state, workflow};
use crate::web::AppState;
use crate::web::api::conv::ApiResult;
use crate::web::api::model::{Config, ConfigCategory, ConfigLabel};
use crate::web::{notify_routes, templates};

/// "Delete in…" presets in days (`web/src/delete-after-core.ts`, `PRESETS`).
pub const DELETE_AFTER_DAYS: [u32; 4] = [14, 30, 182, 365];

/// Labels a user picks: not app-managed (`is_app_label`), not projects, delete schedules or
/// size labels.
pub(crate) fn user_label(name: &str, dev_label: &str) -> bool {
    !thread_state::is_app_label(name, dev_label)
        && !crate::db::projects::is_project(name)
        && !name.starts_with("Delete/")
        && !name.starts_with("Size/")
}

pub async fn config(State(s): State<AppState>) -> ApiResult<Json<Config>> {
    let dev_label = s.cfg.dev.label.clone();
    let dev_name = dev_label.trim().to_string();
    let (scope, labels) =
        s.db.call(move |c| {
            let labels = workflow::list_labels(c)?
                .into_iter()
                .filter(|l| user_label(&l.name, &dev_label))
                .map(|l| ConfigLabel {
                    hue: templates::hue(&l.name),
                    name: l.name,
                    n: l.threads,
                    unread: l.unread_threads,
                })
                .collect();
            Ok((notify_routes::scope(c)?, labels))
        })
        .await?;
    let (src, _) = crate::calendar::store::load_source(&s).await;
    let url = s.cfg.kaihuman.app_url.trim();
    Ok(Json(Config {
        kaihuman_url: (!url.is_empty()).then(|| url.to_string()),
        calendar: s.cfg.calendar.enabled && !matches!(src, Source::Off),
        notify_scope: scope,
        categories: Category::ALL
            .iter()
            .map(|c| ConfigCategory {
                id: c.id().into(),
                label: c.label().into(),
            })
            .collect(),
        delete_after_days: DELETE_AFTER_DAYS.to_vec(),
        labels,
        dev_label: (!dev_name.is_empty()).then_some(dev_name),
    }))
}

#[cfg(test)]
mod tests {
    use super::user_label;

    #[test]
    fn user_labels_only() {
        for l in ["Work", "Receipts", "Deleted", "Sizes"] {
            assert!(user_label(l, "Dev"), "{l}");
        }
        for l in [
            "To do",
            "Snoozed",
            "Muted",
            "Dev",
            "c/feed",
            "To be deleted",
            "Delete/2027-01-01",
            "Delete/junk",
            "Size/10MB+",
            "Projects/Acme",
        ] {
            assert!(!user_label(l, "Dev"), "{l}");
        }
    }
}
