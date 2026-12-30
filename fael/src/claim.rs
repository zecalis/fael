//! `fael claim <id>` and `fael next` — say which branch works on an open
//! issue, so a second agent sees it in `find --kind issue` (`held @<branch>`)
//! and picks another. A bump that stamps `held` with this branch.
//!
//! The check and the write are one step: claimers in one clone (every
//! worktree shares it) take `.claim.lock` in the journal, so of two agents
//! racing for an issue exactly one wins and the other is told who holds it.
//! It gates the claim, never the work: `--force` takes an issue over, a hold
//! whose branch no longer exists is taken over on its own, and nothing here
//! blocks an edit. Across machines a hold is only as fresh as the last
//! `fael sync` — there the lock cannot help.

use crate::{Repo, core, read};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

type Claimed = (core::Row, PathBuf, Vec<String>);

/// One claimer at a time per clone; dropped with the returned file. No git, no
/// journal, no lock — and no branch to claim with either.
fn exclusive(r: &Repo) -> Result<Option<std::fs::File>, String> {
    let Some(dir) = r.journal.as_deref() else {
        return Ok(None);
    };
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(".claim.lock"))
        .map_err(|e| format!("lock: {e}"))?;
    f.lock().map_err(|e| format!("lock: {e}"))?;
    Ok(Some(f))
}

/// Does the branch holding an issue still exist in this clone? A hold made on
/// another machine (it arrives by `fael sync`) lives on a remote-tracking
/// branch here until someone checks it out, so those count too.
fn alive(r: &Repo, branch: &str) -> bool {
    let Some(common) = r.journal.as_deref().and_then(Path::parent) else {
        return false;
    };
    crate::journal::branch_alive(common, branch) || remote_alive(common, branch)
}

/// `refs/remotes/<remote>/<branch>` as a loose ref or a `packed-refs` line.
fn remote_alive(common: &Path, branch: &str) -> bool {
    let loose = std::fs::read_dir(common.join("refs/remotes"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|d| d.path().join(branch).is_file());
    let tail = format!("/{branch}");
    loose
        || std::fs::read_to_string(common.join("packed-refs")).is_ok_and(|p| {
            p.lines().any(|l| {
                l.split_once(' ')
                    .is_some_and(|(_, n)| n.starts_with("refs/remotes/") && n.ends_with(&tail))
            })
        })
}

/// Listing-time view of holds: a hold whose branch no longer exists is
/// already free for `next` and `claim`, so listings show it as free too.
/// In-memory only — the stored hold stays until a claim restamps it (which
/// then warns `(branch gone)`). One refs read per holding branch, however
/// many rows it holds; with no clone to prove death against, keep every hold.
pub(crate) fn hide_dead_holds(r: &Repo, log: &mut core::Log) {
    if r.journal.is_none() {
        return;
    }
    let mut gone: HashMap<String, bool> = HashMap::new();
    for row in &mut log.rows {
        let Some(h) = row.held().map(str::to_string) else {
            continue;
        };
        if *gone.entry(h.clone()).or_insert_with(|| !alive(r, &h)) {
            row.extra.remove("held");
        }
    }
}

fn me(r: &Repo) -> Result<(core::Stamp, String), String> {
    let stamp = crate::stamp(r);
    let Some(branch) = stamp.branch.clone() else {
        return Err("rejected: claim names the branch holding the issue — this checkout is on no branch (detached HEAD or no git); git switch -c <branch> first".into());
    };
    Ok((stamp, branch))
}

pub(crate) fn claim(r: &Repo, id: &str, force: bool) -> Result<Claimed, String> {
    let _lock = exclusive(r)?;
    let log = read(r);
    not_a_chunk(r, &log, id)?;
    let (stamp, branch) = me(r)?;
    take(r, &log, &stamp, &branch, id, force)
}

/// A chunk uid (fael-owned `chunks.json`/`work.json`, no ledger row by that id) is
/// rejected before the branch check: that check's "git switch -c" sent an agent to
/// cut a branch and claim again, when `fael chunk start` was the command
/// (opencode, 2026-12-06).
fn not_a_chunk(r: &Repo, log: &core::Log, id: &str) -> Result<(), String> {
    if core::resolve_row(log, id).is_ok() || !core::chunks_file::is_chunk(r.work_dir(), id) {
        return Ok(());
    }
    Err(format!(
        "rejected: {id} is a chunk, not an issue — claim takes an open issue; `fael chunk start {id}` starts the chunk"
    ))
}

/// A hand-off filed on a branch other than this one is that branch's state to
/// resume, not free work — unless it is addressed to the reader, or carries no
/// branch. `fael claim <id>` still takes it.
fn other_branchs_handoff(x: &core::Row, branch: &str, reader: &str) -> bool {
    core::is_handoff(x)
        && x.branch().is_some_and(|b| b != branch)
        && !x.to_who().is_some_and(|t| core::to_matches(t, reader))
}

/// The best issue to work on next, claimed in the same step: open, not waiting,
/// not another branch's hand-off, routed to nobody or to this reader, not held by a branch that still exists,
/// and linked to no open chunk (a chunk that fixes it owns it — `chunk add/edit
/// --issue`; read off the fael-owned `chunks.json`, fail-open when absent) —
/// ranked like every list (yours, then urgent, then newest).
pub(crate) fn next(r: &Repo, reader: &str) -> Result<Claimed, String> {
    let _lock = exclusive(r)?;
    let (stamp, branch) = me(r)?;
    let log = read(r);
    let day = core::today();
    let dir = r.work_dir();
    let ready: Vec<&core::Row> = core::find(&log, &core::Filter::default())
        .into_iter()
        .filter(|x| core::is_work(&x.kind))
        .filter(|x| x.to_who().is_none_or(|t| core::to_matches(t, reader)))
        .filter(|x| !other_branchs_handoff(x, &branch, reader))
        .filter(|x| !core::row_waiting(x, &day))
        .filter(|x| x.held().is_none_or(|h| h != branch && !alive(r, h)))
        .filter(|x| core::chunks_file::linked_open(dir, &x.id).is_empty())
        .collect();
    let first = core::ranked(ready, Some(reader), |_| 0, core::fresh_ts)
        .into_iter()
        .next()
        .ok_or("rejected: no ready issue or todo — every open one is held, waiting, linked to an open chunk, routed to someone else, or another branch's hand-off (fael find --kind issue)")?;
    take(r, &log, &stamp, &branch, &first.id.clone(), false)
}

fn take(
    r: &Repo,
    log: &core::Log,
    stamp: &core::Stamp,
    branch: &str,
    id: &str,
    force: bool,
) -> Result<Claimed, String> {
    let old = core::resolve_row(log, id)?;
    if !core::is_work(&old.kind) {
        return Err(format!(
            "rejected: {} is a {} — claim takes an open issue or todo",
            old.id, old.kind
        ));
    }
    let mut warns = vec![];
    match old.held() {
        Some(h) if h == branch => return Err(format!("rejected: {} is already held @{h}", old.id)),
        Some(h) if alive(r, h) && !force => {
            return Err(format!(
                "rejected: {} is held @{h} — fael next picks a free issue; --force takes it over",
                old.id
            ));
        }
        Some(h) => warns.push(format!(
            "warning: {} was held @{h}{} — now @{branch}",
            old.id,
            if alive(r, h) { "" } else { " (branch gone)" }
        )),
        None => {}
    }
    // nobody touched it for days: main may have done part of it since
    // (a hold still on it here is a dead branch's or taken by --force)
    let mut free = old.clone();
    free.extra.remove("held");
    if let Some(d) = core::row_untouched(&free, core::now_ms() as i64) {
        warns.push(format!(
            "warning: {0} was untouched for {d}d — check what is left of it first: done? fael close {0} \"<why>\" · part done? fael add todo \"<what is left>\" --supersedes {0}",
            old.id
        ));
    }
    let mut stamped = stamp.clone();
    crate::session::tag_stamp(&r.root, &old.id, &mut stamped);
    let (row, path, mut more) = core::bump_row(
        &r.fael,
        r.journal.as_deref(),
        log,
        &r.cfg,
        &stamped,
        id,
        core::BumpOpts {
            to: None,
            urgent: core::UrgentChange::Keep,
            revisit: None,
            held: Some(branch.to_string()),
            // a claim is not a check: carry the row's old hashes, never restamp
            fh: old.file_hashes().cloned(),
            why: None,
        },
    )?;
    warns.append(&mut more);
    Ok((row, path, warns))
}
