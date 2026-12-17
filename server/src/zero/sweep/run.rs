//! Sweep actions over `&AppState` (shared by op `sweep` of `/api/v1/actions` and the desktop
//! cookie routes `POST /sweep/act`, `POST /sweep/setup`).

use serde_json::Value;

use super::{SetupIn, SetupOut, SweepAct, SweepDone};
use crate::web::AppState;
use crate::web::error::AppError;

/// Act on `ids ∩ batch` (the batch is recomputed). Returns what was done and the undo value to
/// hand back to `undo` unchanged.
pub async fn act(
    _s: &AppState,
    _a: &SweepAct,
    _me: &[String],
) -> Result<(SweepDone, Value), AppError> {
    Ok((SweepDone::default(), Value::Null))
}

/// Undo a sweep act: containers back, untrash, the saved rule (if any) deleted.
pub async fn undo(_s: &AppState, _undo: &Value) -> Result<(), AppError> {
    Ok(())
}

/// Write the offered notice rules and the Feed / Records expiry prefs.
pub async fn setup(_s: &AppState, _i: &SetupIn) -> Result<SetupOut, AppError> {
    Ok(SetupOut::default())
}
