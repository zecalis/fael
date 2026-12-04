//! The scopes an edit-time overlap line compares (issue 01M5D9GB, f5): what the
//! chunk a worktree holds declared (its pair's with it) and what every other
//! unfinished chunk declared — plus each live run's touched files beside its
//! declared scope. Same prefix rule as the board (`under`). Reads the
//! fael-owned `work.json` (live runs) and `chunks.json` (declared scopes,
//! pairs); a chunk with a live run but no index entry still counts by its
//! run's scope, so a writer without `chunks.json` keeps live overlap.

use crate::chunks_file::{self, ChunkEntry};
use crate::work_file::{self, WorkRun};
use crate::work_read::mine;
use crate::{under, within};
use std::collections::BTreeSet;
use std::path::Path;

/// Another unfinished chunk: its declared scope and its live run's touch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Other {
    pub uid: String,
    /// `plan/label` (the uid when it has no label), as `chunk done` names it.
    pub name: String,
    /// The chunk's state as stored (`running`, `open`, `draft`, `review`...).
    pub state: String,
    pub scope: Vec<String>,
    /// The live run's branch, if it has one.
    pub branch: Option<String>,
    /// The live run's client, if reported (e.g. `claude`, `opencode`).
    pub client: Option<String>,
    /// What the partner said it is doing, if reported.
    pub doing: Option<String>,
    /// The live run's `started`, for the `since` the edit line shows.
    pub since: Option<String>,
    /// The live run's `last_seen`, for the `live` vs `stalled Nm` label.
    pub last_seen: Option<String>,
    /// The live run's `touched` so far, less `shared`.
    pub touched: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scopes {
    /// The held chunk (the first when a pair is held).
    pub uid: String,
    /// The held chunk's scope and its pair partners'.
    pub declared: Vec<String>,
    pub others: Vec<Other>,
}

fn unshared(paths: &[String], shared: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|p| !shared.iter().any(|s| under(p, s)))
        .cloned()
        .collect()
}

fn nonempty(s: &Option<String>) -> Option<String> {
    s.clone().filter(|x| !x.is_empty())
}

/// The newest live run of `uid`.
fn live<'a>(runs: &'a [WorkRun], uid: &str) -> Option<&'a WorkRun> {
    runs.iter()
        .filter(|r| r.chunk == uid)
        .max_by(|a, b| a.started.cmp(&b.started))
}

fn other(c: Option<&ChunkEntry>, uid: &str, run: Option<&WorkRun>, shared: &[String]) -> Other {
    let name = match c {
        Some(c) => format!("{}/{}", c.plan, c.label.as_deref().unwrap_or(&c.uid)),
        None => uid.to_string(),
    };
    let scope = c.map(|c| &c.scope).or(run.map(|r| &r.scope));
    Other {
        uid: uid.to_string(),
        name,
        state: c.map_or_else(|| "running".to_string(), |c| c.state.clone()),
        scope: unshared(scope.map_or(&[][..], |s| &s[..]), shared),
        branch: run.and_then(|r| nonempty(&r.branch)),
        client: run.and_then(|r| nonempty(&r.client)),
        doing: run.and_then(|r| nonempty(&r.doing)),
        since: run.map(|r| r.started.clone()).filter(|s| !s.is_empty()),
        last_seen: run.and_then(|r| nonempty(&r.last_seen)),
        touched: unshared(run.map_or(&[][..], |r| &r.touched[..]), shared),
    }
}

/// The worktree's held chunk and the scopes around it, with `shared` paths
/// left out of the others'. `None` with no live run here.
pub fn scopes(dir: &Path, worktree: &str, session: &str, shared: &[String]) -> Option<Scopes> {
    let runs = work_file::read(dir).runs;
    let cf = chunks_file::read(dir);
    let mine_uids: BTreeSet<String> = runs
        .iter()
        .filter(|r| mine(r, worktree, session))
        .map(|r| r.chunk.clone())
        .collect();
    if mine_uids.is_empty() {
        return None;
    }
    let mut team = mine_uids.clone();
    for c in &cf.chunks {
        if mine_uids.contains(&c.uid) {
            team.extend(c.pair.iter().cloned());
        } else if c.pair.iter().any(|p| mine_uids.contains(p)) {
            team.insert(c.uid.clone());
        }
    }
    // the held uid and the declared scope in plan order; a run-only chunk last
    let indexed = |u: &String| cf.chunks.iter().position(|c| &c.uid == u);
    let mut order: Vec<&String> = team.iter().collect();
    order.sort_by_key(|u| indexed(u).unwrap_or(usize::MAX));
    let uid = order
        .iter()
        .find(|u| mine_uids.contains(**u))
        .map(|u| u.to_string())?;
    let declared = order
        .iter()
        .flat_map(|u| match indexed(u) {
            Some(i) => cf.chunks[i].scope.clone(),
            None => live(&runs, u).map(|r| r.scope.clone()).unwrap_or_default(),
        })
        .collect();
    let mut others: Vec<Other> = cf
        .chunks
        .iter()
        .filter(|c| c.unfinished() && !team.contains(&c.uid))
        .map(|c| other(Some(c), &c.uid, live(&runs, &c.uid), shared))
        .filter(|o| !o.scope.is_empty() || !o.touched.is_empty())
        .collect();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for r in &runs {
        let new = !team.contains(&r.chunk) && indexed(&r.chunk).is_none();
        if new && seen.insert(r.chunk.as_str()) {
            let o = other(None, &r.chunk, live(&runs, &r.chunk), shared);
            if !o.scope.is_empty() || !o.touched.is_empty() {
                others.push(o);
            }
        }
    }
    Some(Scopes {
        uid,
        declared,
        others,
    })
}

impl Scopes {
    /// The unfinished chunk whose scope covers `file` when `file` is outside
    /// the held chunk's own, or whose live run touched `file` even inside it.
    /// Touched wins: a live file beats a declared dir. A `docs/` or `shared`
    /// path is nobody's; no declared scope = nothing to compare.
    pub fn overlap(&self, file: &str, shared: &[String]) -> Option<&Other> {
        self.touched_overlap(file, shared)
            .or_else(|| self.scope_overlap(file, shared))
    }

    /// The unfinished chunk whose declared scope covers `file` when `file` is
    /// outside the held chunk's own.
    pub fn scope_overlap(&self, file: &str, shared: &[String]) -> Option<&Other> {
        let nobody = file.starts_with("docs/") || shared.iter().any(|s| under(file, s));
        let mine = self.declared.iter().any(|d| within(file, d));
        (!self.declared.is_empty() && !nobody && !mine)
            .then(|| {
                self.others
                    .iter()
                    .find(|o| o.scope.iter().any(|d| under(file, d)))
            })
            .flatten()
    }

    /// The unfinished chunk whose live run touched `file`, even inside the
    /// held chunk's own scope. A prefix either way counts (`src/` covers
    /// `src/a.rs`), the board's rule; `docs/` and `shared` stay nobody's.
    pub fn touched_overlap(&self, file: &str, shared: &[String]) -> Option<&Other> {
        let nobody = file.starts_with("docs/") || shared.iter().any(|s| under(file, s));
        (!self.declared.is_empty() && !nobody)
            .then(|| {
                self.others.iter().find(|o| {
                    !o.touched.is_empty()
                        && o.touched.iter().any(|t| under(file, t) || under(t, file))
                })
            })
            .flatten()
    }
}

#[cfg(test)]
#[path = "work_scopes_tests.rs"]
mod tests;
