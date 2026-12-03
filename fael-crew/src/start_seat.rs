//! Who holds the seat a start wants: same-session resume and the read-only seat
//! probes the CLI cuts a branch past. Split out of `start.rs` (file-size ratchet).

use super::State;
use super::chunk::{Here, Row, row};
use super::holder::{branch_in_worktree, holder_detail, live_in_worktree, members};
use super::lookup::{lookup, no_chunk};
use super::start::{Started, prev};
use super::start_brief::brief;
use super::store::{Store, err};
use rusqlite::Transaction;

/// A retry from the session holding the chunk: the live brief again, not a
/// takeover. `None` = another session holds it (or none does) — the caller
/// runs the usual held/blocked checks.
pub(super) fn reuse_live(
    tx: &Transaction,
    first: &Row,
    ms: &[String],
    session: Option<&str>,
    stale: &str,
    here: &Here,
) -> Result<Option<Started>, String> {
    let Some(session) = session else {
        return Ok(None);
    };
    if first.state != State::Running {
        return Ok(None);
    }
    let Some((live, held)) = holder_detail(tx, first.id)? else {
        return Ok(None);
    };
    if held.as_deref() != Some(session) {
        return Ok(None);
    }
    // same-session retry resumes the recorded seat: the checkout must still match,
    // or the retry fails with the recorded location and no mutation (a cut first
    // with stale run data would assign work to the wrong branch).
    let (live_wt, live_br): (Option<String>, Option<String>) = tx
        .query_row(
            "SELECT worktree, branch FROM run WHERE chunk = ?1 AND ended IS NULL ORDER BY id DESC LIMIT 1",
            [first.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(err)?;
    if let Some(wt) = live_wt.as_deref()
        && wt != here.worktree
    {
        let br = live_br.as_deref().unwrap_or("detached HEAD");
        return Err(format!(
            "rejected: chunk {} is live as run {live} in {wt} on {br} — resume there (you are in {} on {}) — no new run, checkout unchanged; try `fael chunk start {}` in {wt} on {br}",
            first.uid,
            here.worktree,
            here.branch.unwrap_or("detached HEAD"),
            first.uid
        ));
    }
    if let Some(br) = live_br.as_deref()
        && here.branch != Some(br)
    {
        let wt = live_wt.as_deref().unwrap_or("no worktree");
        return Err(format!(
            "rejected: chunk {} is live as run {live} in {wt} on {br} — resume there (you are on {}) — no new run, checkout unchanged; try `fael chunk start {}` on {br} in {wt}",
            first.uid,
            here.branch.unwrap_or("detached HEAD"),
            first.uid
        ));
    }
    let same = ms.iter().all(|m| {
        row(tx, m).is_ok_and(|r| {
            r.state != State::Running
                || tx
                    .query_row(
                        "SELECT start FROM run WHERE chunk = ?1 AND ended IS NULL ORDER BY id DESC LIMIT 1",
                        [r.id],
                        |q| q.get::<_, String>(0),
                    )
                    .is_ok_and(|s| s == live)
        })
    });
    if !same {
        return Ok(None);
    }
    let mut chunks = Vec::new();
    for m in ms {
        let r = row(tx, m)?;
        let mut b = brief(tx, r.id, 1, Some(&live), stale)?;
        b.resume = prev(tx, r.id)?;
        chunks.push(b);
    }
    Ok(Some(Started {
        run: live,
        chunks,
        orphaned: Vec::new(),
        resumed: true,
        forced: Vec::new(),
        worktree: live_wt,
        branch: live_br,
    }))
}

impl Store {
    /// Another chunk's latest run sitting on `branch` in `worktree`, outside this
    /// chunk and its pair group — the branch seat the CLI cuts a fresh branch to
    /// avoid. None = the branch is free (or this chunk's own).
    pub fn branch_owner(
        &self,
        uid: &str,
        worktree: &str,
        branch: &str,
    ) -> Result<Option<(String, String)>, String> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let (id, _, _) = lookup(&tx, uid)?.ok_or_else(|| no_chunk(uid))?;
        let ms = members(&tx, id)?;
        Ok(branch_in_worktree(&tx, worktree, branch, &ms)?.pop())
    }

    /// Live, non-stalled runs of other known sessions in `worktree` — the seat
    /// refusals a fresh start must not cut a branch past. Empty = no live clash.
    pub fn live_blockers(
        &self,
        uid: &str,
        worktree: &str,
        session: Option<&str>,
        stale: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let (id, _, _) = lookup(&tx, uid)?.ok_or_else(|| no_chunk(uid))?;
        let ms = members(&tx, id)?;
        live_in_worktree(&tx, worktree, &ms, None, session, stale)
    }

    /// Same-session resume would succeed: the chunk (and its pair group) is live
    /// under this session on this checkout. The CLI cuts no branch past it —
    /// resume keeps the recorded run/branch/base even when the upstream is gone.
    pub fn is_resume(
        &self,
        uid: &str,
        session: Option<&str>,
        worktree: &str,
        branch: Option<&str>,
    ) -> Result<bool, String> {
        let Some(session) = session else {
            return Ok(false);
        };
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let (id, _, state) = lookup(&tx, uid)?.ok_or_else(|| no_chunk(uid))?;
        if state != "running" {
            return Ok(false);
        }
        let Some((live, held)) = holder_detail(&tx, id)? else {
            return Ok(false);
        };
        if held.as_deref() != Some(session) {
            return Ok(false);
        }
        let (live_wt, live_br): (Option<String>, Option<String>) = tx
            .query_row(
                "SELECT worktree, branch FROM run WHERE chunk = ?1 AND ended IS NULL ORDER BY id DESC LIMIT 1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(err)?;
        if live_wt.as_deref() != Some(worktree) {
            return Ok(false);
        }
        if let Some(br) = live_br.as_deref()
            && branch != Some(br)
        {
            return Ok(false);
        }
        let ms = members(&tx, id)?;
        for m in &ms {
            let (rid, _, rstate) = lookup(&tx, m)?.ok_or_else(|| no_chunk(m))?;
            if rstate == "running" {
                let s: Option<String> = tx
                    .query_row(
                        "SELECT start FROM run WHERE chunk = ?1 AND ended IS NULL ORDER BY id DESC LIMIT 1",
                        [rid],
                        |q| q.get(0),
                    )
                    .map_err(err)?;
                if s.as_deref() != Some(&live) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}
