//! The core read seam (crew-split): every hook, `find` and `refs` read
//! chunk data through here — never `fael_crew` directly. Opened read-only and
//! returning empty when `crew.db` (or its `fael.db` predecessor) or the plan
//! tables are missing, so core works with no crew installed.
//!
//! Thin entry only — the pure math lives in `pure` (verbs, overlap, shared,
//! rules, session files), the SQLite reads in `db` (crew owns the write side
//! and the migrations; this keeps its own read-only SQL so `fael-core` never
//! depends on `fael-crew`).

mod checkpoint;
mod db;
mod db_runs;
mod drift;
pub(crate) mod elsewhere;
mod inbox;
mod pure;
mod ready;
mod report;
mod scopes;
mod touch;

/// A chunk's brief, as `chunk show` prints the fields core reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brief {
    pub uid: String,
    pub title: String,
    pub brief: String,
    pub plan: String,
    pub plan_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanRow {
    pub id: i64,
    pub app: String,
    pub name: String,
    pub title: String,
    pub area: String,
    pub state: String,
    pub parent: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StatsRun {
    pub started: String,
    pub ended: Option<String>,
    pub pr: Option<i64>,
    pub branch: Option<String>,
    pub chunk: String,
    pub session: Option<String>,
    /// The chunk is `after` a chunk with an agent hand-off written before this run started.
    pub after_handoff: bool,
    /// An agent done/review event fell inside the run's span.
    pub done: bool,
}

/// One run row's client-reported attribution for the stats `models` join:
/// everything NULL-able, like the table.
#[derive(Debug, Clone)]
pub struct RunAttribution {
    pub client: Option<String>,
    pub model: Option<String>,
    pub cost: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedRun {
    pub plan: String,
    pub session: Option<String>,
    pub branch: Option<String>,
    pub ended: String,
}

pub use checkpoint::last_note;
pub use db::{
    all_plans, brief_row, chunk_brief, chunk_issues, db_at, db_for, ended_runs, has_held, held,
    is_chunk, linked_open_chunks, mark_model, mark_model_session, mark_seen, mark_seen_session,
    plan_by_name,
};
pub use db_runs::flow_runs;
pub use db_runs::model_runs;
pub use drift::{Drift, drift, in_conn as drift_in};
pub use elsewhere::{
    Elsewhere, chunk_elsewhere, register_repo, repos as elsewhere_repos, row_elsewhere,
};
pub use inbox::notes as inbox_notes;
pub use pure::{
    CHUNK_VERBS, LANE_LINE, PLAN_VERBS, STACK_LINE, held_session_db, held_session_file, in_tmp,
    is_scratch, main_root_for, overlap, registered, rules, rules_full, rules_start, shared,
    wait_hint,
};
pub use ready::{first_ready, kickoff_text, ready_in};
pub use report::{mark_report, mark_report_session};
pub use scopes::{Other, Scopes, scopes};
pub use touch::mark_touched;
