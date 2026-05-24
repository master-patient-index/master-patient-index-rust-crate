//! Loco tasks (run via `master-patient-index task <name>`).
//!
//! Each task exposes a pure helper function for unit testing and a `Task`
//! impl for CLI wiring.

pub mod reindex;

pub use reindex::ReindexTask;
