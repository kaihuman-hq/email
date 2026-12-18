//! Inbox zero help (plan `docs/plans/zero-plan.md`): Sweep batches (`sweep`), rule suggestions
//! learned from `triage_log` (`suggest`), notice kinds (`notice`, re-export of
//! `workflow::notice`). API shapes: plan section 5, `docs/workflow-api.md`, "Inbox zero".

pub mod notice;
pub mod suggest;
pub mod sweep;
