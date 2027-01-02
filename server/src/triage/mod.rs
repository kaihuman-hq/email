//! Triage: deterministic rules first, optional AI fallback.

pub mod ai;
pub mod dest;
pub mod machine;
pub mod pitch;
pub mod repair;
pub mod rules;

pub use dest::suggest_dest;
