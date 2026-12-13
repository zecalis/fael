//! The lifecycle panel's disk half (decision 01M5528X): which open rows are *held* —
//! some but not all stamped files changed, what the Held line asks about. The counts
//! themselves are `core::stats::lifecycle`.

use super::changed::{Blobs, STAMP_MAX_BYTES, file_verdict, mark_dormant, resolve};
use crate::core;
use std::collections::HashSet;

/// This repo's log marked dormant/retired now, and the ids of its held rows: the disk half
/// both the lifecycle panel and the decision yield (`value.decision_by_state`) read.
pub(crate) fn marked(r: &crate::Repo) -> (core::Log, HashSet<String>) {
    let mut log = crate::read(r);
    mark_dormant(r, &mut log);
    let al = crate::aliases::load(r, &log, false);
    let mut blobs = Blobs::new();
    let held: HashSet<String> = log
        .rows
        .iter()
        .filter(|w| !log.dormant.contains(&w.id) && is_held(w, r, &al, &mut blobs))
        .map(|w| w.id.clone())
        .collect();
    (log, held)
}

/// Some stamped file changed and the row is not dormant (not every one did). An issue
/// keeps its own edit ask and a claimed row is work in progress — never held.
fn is_held(w: &core::Row, r: &crate::Repo, al: &core::Aliases, blobs: &mut Blobs) -> bool {
    !changed_files(w, r, al, blobs).is_empty()
}

/// The stamped files of `w` that differ from disk now (through renames): empty for an
/// issue, a claimed row, a row with no stamp, or one whose files all still match.
fn changed_files(
    w: &core::Row,
    r: &crate::Repo,
    al: &core::Aliases,
    blobs: &mut Blobs,
) -> Vec<String> {
    if core::is_work(&w.kind) || w.held().is_some() {
        return vec![];
    }
    let Some(fh) = w.file_hashes() else {
        return vec![];
    };
    fh.iter()
        .filter(|(f, v)| {
            let (Some(want), Some(target)) = (v.as_str(), resolve(al, &r.root, f)) else {
                return false;
            };
            file_verdict(want, &target, &r.root, blobs, STAMP_MAX_BYTES) == Some(true)
        })
        .map(|(f, _)| f.clone())
        .collect()
}

/// A bare bump on a row whose stamped files changed is the still-true verdict on a held
/// or dormant row (decision 01M6BN5T: gate judgments, reject once with the whole retry).
/// The verdict must say what still holds (`--why`), so a later reader sees evidence, not
/// a bare restamp: in vela, colony and fael 82–96% of the asks ended in a bare bump.
/// fael checks only that the answer is there, never whether it is right.
pub(crate) fn bump_gate(
    r: &crate::Repo,
    log: &core::Log,
    id: &str,
    why: Option<&str>,
) -> Result<(), String> {
    if why.is_some_and(|w| !w.trim().is_empty()) {
        return Ok(());
    }
    let Ok(row) = core::resolve_row(log, id) else {
        return Ok(()); // the bump itself reports a bad id
    };
    let al = crate::aliases::load(r, log, false);
    let changed = changed_files(row, r, &al, &mut Blobs::new());
    let Some(f) = changed.first() else {
        return Ok(());
    };
    let s = core::abbrev(log).short(&row.id).to_string();
    Err(format!(
        "rejected: nothing written — a bump on a {} whose files changed is the still-true verdict and names no evidence — try `fael bump {s} --why \"still holds: {f} <what in it says so>\"` (an unrelated edit: --why \"unrelated edit\")",
        row.kind
    ))
}

/// The panel `fael stats` leads with: one line per kind, `decisions: live 4 · held 1 ·
/// dormant 7 · retired 12`. No rows at all = no panel.
pub(super) fn print(l: &core::stats::Lifecycle) {
    for line in lines(l) {
        println!("{line}");
    }
}

/// The same panel as lines, so the short default can tag each with its section.
pub(super) fn lines(l: &core::stats::Lifecycle) -> Vec<String> {
    if l.is_empty() {
        return vec![];
    }
    let mut out = vec!["rows (this repo):".to_string()];
    for (kind, s) in [
        ("decision", &l.decision),
        ("issue", &l.issue),
        ("todo", &l.todo),
        ("note", &l.note),
    ] {
        // a repo with no todo yet keeps its three lines
        if kind == "todo" && *s == Default::default() {
            continue;
        }
        out.push(format!(
            "  {kind}: live {} · held {} · dormant {} · retired {}",
            s.live, s.held, s.dormant, s.retired
        ));
    }
    if l.report_closed > 0 {
        out.push(format!(
            "  issues from a report, closed: {}",
            l.report_closed
        ));
    }
    out
}
