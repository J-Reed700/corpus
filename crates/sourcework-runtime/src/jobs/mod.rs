//! Durable background jobs: SQLite store and runtime dispatcher.
//!
//! Pure job contract types (`JobRecord`, `JobStatus`, `JobDto`, `NewJob`,
//! `JobOutcome`, `JobFailure`, `JobKindConfig`, `RecoveryPolicy`, `Backoff`,
//! `admission`, `rank`) live in `sourcework_core::shared::runtime::jobs` and
//! are re-exported here for callers using the runtime.

mod arrivals;
mod attempt;
mod repository;
mod runtime;

pub use repository::JobStore;
pub use runtime::{
    JobContext, JobHandler, JobKindRegistration, JobRuntime, RegistrationFailure, REPEATED_FAILURE,
};
pub use sourcework_core::shared::runtime::jobs::{
    admission, current_observer, current_rank, observing, rank, AdmissionObserver, Admitted,
    Backoff, Deferral, HeldSlot, JobDto, JobFailure, JobKindConfig, JobOutcome, JobRecord,
    JobStatus, NewJob, QueueExit, QueuedRequest, RankScope, RankTicket, RankWatcher,
    RecoveryPolicy, StagedResult, STATUS_EVENT,
};

#[cfg(test)]
mod continue_tests;
#[cfg(test)]
mod crash_guard_tests;
#[cfg(test)]
mod never_stuck_tests;
#[cfg(test)]
mod tests;
