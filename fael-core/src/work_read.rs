//! What hooks and stats read off the fael-owned work context (§5a/§5b): the
//! live runs in `work.json` and the ended-run history in `runs.jsonl`. One
//! bounded file read each, no spawn, no sqlite; absent files read empty.

use crate::work_file::{WorkRun, read};
use std::path::{Path, PathBuf};

/// The history file: `<journal>/runs.jsonl`, beside `work.json`.
pub fn runs_path(dir: &Path) -> PathBuf {
    dir.join("runs.jsonl")
}

/// One ended-run history line (§5b), appended by crew at run end. `plan`
/// is the contract addition of decision 01M913C2 (retired notes).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HistoryRun {
    #[serde(default)]
    pub v: u8,
    pub run: String,
    pub chunk: String,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub started: String,
    #[serde(default)]
    pub ended: String,
    #[serde(default)]
    pub pr: Option<i64>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub after_handoff: bool,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub cost: Option<f64>,
}

/// Every ended run row, oldest first; a line that does not parse is skipped.
/// A writer may append a row again (a cost reported after the run ended):
/// the last line per `(run, chunk)` wins, in its first line's place.
pub fn history(dir: &Path) -> Vec<HistoryRun> {
    let mut out: Vec<HistoryRun> = vec![];
    let mut at: std::collections::HashMap<(String, String), usize> = Default::default();
    let text = std::fs::read_to_string(runs_path(dir)).unwrap_or_default();
    for h in text
        .lines()
        .filter_map(|l| serde_json::from_str::<HistoryRun>(l).ok())
    {
        match at.get(&(h.run.clone(), h.chunk.clone())) {
            Some(&i) => out[i] = h,
            None => {
                at.insert((h.run.clone(), h.chunk.clone()), out.len());
                out.push(h);
            }
        }
    }
    out
}

/// The run's own worktree, or one bound to `session` (an empty session
/// matches by worktree only) — what the hook lines read.
pub fn mine(r: &WorkRun, worktree: &str, session: &str) -> bool {
    r.worktree.as_deref() == Some(worktree)
        || (!session.is_empty() && r.session.as_deref() == Some(session))
}

/// The predicate the hook stamps write by: this worktree's run when it is
/// unbound or bound to `session`, or any run bound to `session` — another
/// session in the same worktree never stamps a run it does not hold.
pub fn stamps(r: &WorkRun, worktree: &str, session: &str) -> bool {
    let bound = r.session.as_deref().filter(|s| !s.is_empty());
    (r.worktree.as_deref() == Some(worktree) && bound.is_none_or(|s| s == session))
        || (!session.is_empty() && bound == Some(session))
}

/// The live runs this worktree or session holds, in file order.
pub fn held(dir: &Path, worktree: &str, session: &str) -> Vec<WorkRun> {
    read(dir)
        .runs
        .into_iter()
        .filter(|r| mine(r, worktree, session))
        .collect()
}

/// A checkpoint note: event id, text, `at` (when the writer records it),
/// the run's client (`""` when never reported) and the writer session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastNote {
    pub id: String,
    pub text: String,
    pub at: Option<String>,
    pub client: String,
    pub session: Option<String>,
}

/// The first held run's chunk uid and its latest non-empty note.
pub fn last_note(dir: &Path, worktree: &str, session: &str) -> Option<(String, Option<LastNote>)> {
    let r = held(dir, worktree, session).into_iter().next()?;
    let client = r.client.clone().unwrap_or_default();
    let note = r
        .notes
        .iter()
        .rev()
        .find(|n| !n.text.is_empty())
        .map(|n| LastNote {
            id: n.id.clone(),
            text: n.text.clone(),
            at: n.at.clone(),
            client,
            session: n.session.clone(),
        });
    Some((r.chunk, note))
}

/// One inbox note: event id, text and writer session.
pub type Note = (String, String, Option<String>);

/// The first held run's uid and its notes, oldest first, minus those written
/// from the run's own worktree (its own checkpoints, decision 01M88ZGB).
pub fn inbox(dir: &Path, worktree: &str, session: &str) -> Option<(String, Vec<Note>)> {
    let r = held(dir, worktree, session).into_iter().next()?;
    let own = r.worktree.clone().unwrap_or_default();
    let notes = r
        .notes
        .into_iter()
        .filter(|n| !n.text.is_empty())
        .filter(|n| own.is_empty() || n.worktree.as_deref().unwrap_or("") != own)
        .map(|n| (n.id, n.text, n.session))
        .collect();
    Some((r.chunk, notes))
}

/// What changed under a running chunk, as crew recorded it in the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drift {
    pub uid: String,
    /// The newest drifting edit event: a later edit is a new drift.
    pub event: String,
    pub fields: Vec<String>,
}

impl Drift {
    /// The one line the hook says.
    pub fn text(&self) -> String {
        format!(
            "fael: chunk {0} brief changed since you started ({1}) — read it: fael chunk show {0}\n",
            self.uid,
            self.fields.join(", ")
        )
    }
}

/// The first held run's drift; `None` when it has none or no field.
pub fn drift(dir: &Path, worktree: &str, session: &str) -> Option<Drift> {
    let r = held(dir, worktree, session).into_iter().next()?;
    let d = r.drift.filter(|d| !d.fields.is_empty())?;
    Some(Drift {
        uid: r.chunk,
        event: d.event,
        fields: d.fields,
    })
}

#[cfg(test)]
#[path = "work_read_tests.rs"]
mod tests;
