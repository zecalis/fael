//! `log.dormant` / `log.retired` fill, split out of changed.rs at the
//! 400-line ratchet: the two entry points over the same body.

use crate::core;
use std::collections::HashSet;

/// Fill `log.dormant` for a pull (`find`, `kickoff`, session start, chunk
/// start): every open row checked at the stamp-side cap, one blob cache.
pub(crate) fn mark_dormant(r: &crate::Repo, log: &mut core::Log) {
    let al = crate::aliases::load(r, log, false);
    mark_dormant_with(r, log, &al);
}

/// `mark_dormant` for session start: the same dormant set, but the merged-branch
/// proof runs only for notes a start can hand over (`retired::ids_for_start`).
pub(crate) fn mark_dormant_start(r: &crate::Repo, log: &mut core::Log) {
    let al = crate::aliases::load(r, log, false);
    // neither reads what the other finds: file hashing beside the git proof
    let (ids, retired) = std::thread::scope(|s| {
        let dormant = s.spawn(|| dormant_ids(r, log, &al));
        let retired = crate::hook::retired::ids_for_start(r, log);
        let ids = dormant
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e));
        (ids, retired)
    });
    log.dormant = ids.union(&retired).cloned().collect();
    log.retired = retired;
}

/// `mark_dormant` over caller-supplied aliases — the write path (`fael add`)
/// passes `aliases::cached`, so it fills dormant/retired without building the
/// rename cache (`mark_dormant` would, and a build there freezes pre-rename
/// state a later hook edit trusts instead of rebuilding — the aliases rename
/// tests).
pub(crate) fn mark_dormant_with(r: &crate::Repo, log: &mut core::Log, al: &core::Aliases) {
    let ids = dormant_ids(r, log, al);
    // retired notes (chunk done, branch merged) are off the live path like dormant ones
    let retired = crate::hook::retired::ids(r, log, true);
    log.dormant = ids.union(&retired).cloned().collect();
    log.retired = retired;
}

/// `log.dormant` by file change alone: no retired proof, so no git spawn. For
/// a caller that reads decisions only — retired holds notes, never decisions
/// (the `add` cap, fael:01M5CPNJ).
pub(crate) fn mark_dormant_files(r: &crate::Repo, log: &mut core::Log) {
    let al = crate::aliases::load(r, log, false);
    log.dormant = dormant_ids(r, log, &al);
}

fn dormant_ids(r: &crate::Repo, log: &core::Log, al: &core::Aliases) -> HashSet<String> {
    let hide: HashSet<&str> = core::closed(log)
        .union(&core::superseded(log))
        .copied()
        .collect();
    let open: Vec<&core::Row> = log
        .rows
        .iter()
        .filter(|w| !hide.contains(w.id.as_str()))
        .collect();
    let mut blobs = super::prehash(&open, &r.root, al, super::STAMP_MAX_BYTES);
    open.into_iter()
        .filter(|w| super::dormant(w, &r.root, al, &mut blobs, super::STAMP_MAX_BYTES))
        .map(|w| w.id.clone())
        .collect()
}
