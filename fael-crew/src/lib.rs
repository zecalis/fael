//! Plans and chunks (SPEC-fael-board): the SQLite store of sections and chunks, and the
//! chunk state table. A state changes only by a command or by live git — never guessed.

mod agent;
mod amend;
mod apply;
mod apply_graph;
pub mod args;
mod backup;
mod bill;
mod bill_wait;
mod board;
mod board_math;
mod brief;
mod chunk;
mod chunk_add;
mod drift;
mod ended;
mod export;
pub mod fabin;
pub mod gitx;
mod handoff;
pub mod help;
mod holder;
pub mod ids;
mod issue;
mod joint;
pub mod journalx;
pub mod ledger;
pub mod ledger_drift;
mod lookup;
mod r#move;
pub mod overlap;
mod owner;
mod parent;
mod plan_edit;
mod plan_lint;
mod ready;
pub mod repox;
mod schema;
mod secret;
mod section;
mod shared;
mod start;
mod start_brief;
mod start_seat;
pub mod state;
mod state_hint;
mod status;
mod store;
pub mod text;
mod touch;
mod work_file;
mod work_history;
mod work_pull;
pub mod workdrift;
pub mod workinbox;
pub mod workitems;

pub use agent::{Copy, Outside, RunRow};
pub use apply::Op;
pub use args::Args;
pub use bill::Bill;
pub use board::{
    Blocker, Board, Chunk as BoardChunk, CostWindow, Dodge, DonePr, Handoff as BoardHandoff,
    ModelRow, Models, OverlapHow, Plan as BoardPlan, Run as BoardRun,
};
pub use board_math::{overlap, overlap_how, overlaps};
pub use brief::rules;
pub use chunk::{Fields, Here};
pub use drift::{Drift, Live, Shut};
pub use ended::EndedRun;
pub use export::{export, export_json, export_section, feed};
pub use gitx::{GIT, git_cmd};
pub use ids::{looks_like_id, now_ms, rfc3339, ts_ms, ulid};
pub use issue::Fixer;
pub use joint::Joint;
pub use owner::Owner;
pub use ready::{Ready, Unmet};
pub use shared::shared;
pub use start::{Brief, Start, Started};
pub use status::Side as StatusSide;
pub use store::{PlanRow, StatsRun, Store, db_at};

/// A chunk's one stored state (SPEC §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Draft,
    Open,
    Running,
    Waiting,
    Review,
    Done,
    Replaced,
    Dropped,
    Parked,
}

const ALL: [State; 9] = [
    State::Draft,
    State::Open,
    State::Running,
    State::Waiting,
    State::Review,
    State::Done,
    State::Replaced,
    State::Dropped,
    State::Parked,
];

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Draft => "draft",
            State::Open => "open",
            State::Running => "running",
            State::Waiting => "waiting",
            State::Review => "review",
            State::Done => "done",
            State::Replaced => "replaced",
            State::Dropped => "dropped",
            State::Parked => "parked",
        }
    }

    pub fn parse(s: &str) -> Option<State> {
        ALL.into_iter().find(|st| st.as_str() == s)
    }

    /// Meets an `after` that names it.
    pub fn closed(self) -> bool {
        matches!(self, State::Done | State::Dropped)
    }

    /// No transition leaves it.
    pub fn terminal(self) -> bool {
        matches!(self, State::Done | State::Dropped | State::Replaced)
    }

    /// The command that sets this state — what a rejected transition points at.
    fn command(self) -> &'static str {
        match self {
            State::Draft => "fael chunk add (no brief)",
            State::Open => {
                "fael chunk add (with a brief) · fael chunk answer · fael chunk after · fael chunk unpark"
            }
            State::Running => "fael chunk start",
            State::Waiting => "fael chunk wait --on owner|data",
            State::Review => "fael chunk done [--out <path>]",
            State::Done => "fael chunk done --pr N[,M...] · fael chunk accept",
            State::Replaced => "fael chunk apply (merge · split)",
            State::Dropped => "fael chunk drop",
            State::Parked => "fael chunk park",
        }
    }
}

/// SPEC §1: may a chunk in `from` move to `to`? The reject names the state's command
/// and the states it can be reached from.
pub fn check(from: State, to: State) -> Result<(), String> {
    if allowed(from, to) {
        return Ok(());
    }
    let froms: Vec<&str> = ALL
        .into_iter()
        .filter(|&f| f != to && allowed(f, to))
        .map(State::as_str)
        .collect();
    Err(format!(
        "rejected: a {} chunk cannot become {} — try {} to set it, from {}",
        from.as_str(),
        to.as_str(),
        to.command(),
        if froms.is_empty() {
            "nothing".to_string()
        } else {
            froms.join(" | ")
        }
    ))
}

fn allowed(from: State, to: State) -> bool {
    use State::*;
    !from.terminal()
        && match to {
            // answer (waiting, review) · after (running) · unpark
            Open => matches!(from, Draft | Waiting | Review | Running | Parked),
            // a data wait past its date is ready (SPEC §2)
            Running => matches!(from, Open | Waiting),
            Waiting => matches!(from, Draft | Open | Running),
            Review => from == Running,
            // `done --pr` (the owner said push pr: that is the ok) · owner accept
            Done => matches!(from, Running | Review),
            Replaced | Dropped => true,
            Parked => matches!(from, Draft | Open | Waiting | Running),
            Draft => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_round_trip() {
        for s in ALL {
            assert_eq!(State::parse(s.as_str()), Some(s));
        }
        assert_eq!(State::parse("blocked"), None);
    }

    #[test]
    fn the_spec_table() {
        use State::*;
        for (from, to) in [
            (Draft, Open),
            (Open, Running),
            (Draft, Waiting),
            (Open, Waiting),
            (Running, Waiting),
            (Waiting, Running),
            (Waiting, Open),
            (Running, Review),
            (Running, Parked),
            (Review, Done),
            (Running, Done),
            (Open, Replaced),
            (Review, Dropped),
            (Open, Parked),
            (Parked, Open),
        ] {
            assert!(check(from, to).is_ok(), "{from:?} → {to:?}");
        }
        for (from, to) in [
            (Draft, Running),
            (Open, Done),
            (Done, Open),
            (Replaced, Dropped),
            (Review, Parked),
        ] {
            assert!(check(from, to).is_err(), "{from:?} → {to:?}");
        }
        let e = check(Open, Done).unwrap_err();
        assert!(
            e.contains("fael chunk done --pr N") && e.contains("from running | review"),
            "{e}"
        );
    }
}
