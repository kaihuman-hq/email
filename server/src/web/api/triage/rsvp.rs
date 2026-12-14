//! `POST /api/v1/threads/{id}/rsvp` `{"answer":"yes"|"maybe"|"no"}`: answer the invite in the
//! thread's newest message (core `ai_routes::thread_rsvp_core`); the thread moves to Done.

use axum::Json;
use axum::extract::{Path, State};

use crate::ics::PartStat;
use crate::web::AppState;
use crate::web::ai_routes::{RsvpVia, thread_rsvp_core};
use crate::web::api::conv::{ApiError, ApiResult};
use crate::web::api::model::{RsvpIn, RsvpOut};
use crate::web::api::thread::answer_word;

/// `yes` / `maybe` / `no` to the stored answer.
fn parse_answer(a: &str) -> Option<PartStat> {
    match a {
        "yes" => Some(PartStat::Accepted),
        "maybe" => Some(PartStat::Tentative),
        "no" => Some(PartStat::Declined),
        _ => None,
    }
}

pub async fn rsvp(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<RsvpIn>,
) -> ApiResult<Json<RsvpOut>> {
    let a = parse_answer(body.answer.trim())
        .ok_or_else(|| ApiError::bad("bad_answer", "answer must be yes, maybe or no"))?;
    let o = thread_rsvp_core(&s, id, a).await?;
    Ok(Json(RsvpOut {
        answer: answer_word(a).into(),
        via: match o.via {
            RsvpVia::Calendar => "calendar",
            RsvpVia::Outbox => "mail",
        }
        .into(),
        moved: o.moved,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        for w in ["yes", "maybe", "no"] {
            assert_eq!(answer_word(parse_answer(w).unwrap()), w);
        }
        for bad in ["", "accepted", "YES", "remove"] {
            assert!(parse_answer(bad).is_none(), "{bad}");
        }
    }
}
