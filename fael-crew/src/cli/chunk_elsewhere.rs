//! Where a chunk uid lives when this repo's crew.db does not hold it (plan
//! fael-friction-2 show-elsewhere): read-only, never running the command
//! elsewhere. Labels are per plan, so only a uid or an 8+-char prefix
//! resolves across repos.
//!
//! Crew-owned (crate-cut): scans the repo registries (the board's `projects`
//! plus core's ledger-write `repos`), never usage history and never the
//! ledger — registration, not faked history, is what resolves. No sqlite
//! outside crew.db opens here; each candidate's own crew.db answers.

use crate::Repo;
use std::collections::HashSet;
use std::path::PathBuf;

fn read_list(path: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(PathBuf::from)
        .collect()
}

fn candidates() -> Vec<PathBuf> {
    let state = fael_crew::state::state_dir();
    let mut out = vec![];
    let mut seen = HashSet::new();
    for p in read_list(&state.join("projects"))
        .into_iter()
        .chain(read_list(&state.join("repos")))
    {
        if p.as_os_str().is_empty() || !p.exists() {
            continue;
        }
        if seen.insert(p.clone()) {
            out.push(p);
        }
    }
    out
}

pub(crate) fn elsewhere(r: &Repo, tok: &str) -> Option<PathBuf> {
    let t = tok.trim();
    if !fael_crew::ids::looks_like_id(t) {
        return None;
    }
    let home = fael_crew::journalx::main_root_for(&r.root, r.journal.as_deref());
    let mut seen = HashSet::from([home.clone()]);
    let mut hit: Option<PathBuf> = None;
    let mut roots = candidates();
    if !roots.iter().any(|p| p == &r.root) {
        roots.push(r.root.clone());
    }
    for root in roots {
        let journal = fael_crew::journalx::journal_root(&root);
        let main = fael_crew::journalx::main_root_for(&root, journal.as_deref());
        if !seen.insert(main.clone()) {
            continue;
        }
        let fael = root.join(".fael");
        let db = fael_crew::db_at(journal.as_deref().unwrap_or(&fael));
        if !db.exists() {
            continue;
        }
        let Ok(s) = fael_crew::Store::open(&db) else {
            continue;
        };
        if s.is_chunk(t) {
            if hit.is_some() {
                return None;
            }
            hit = Some(main);
        }
    }
    if hit.as_deref() == Some(home.as_path()) {
        return None;
    }
    hit
}

/// A full uid names one chunk (uids are fixed-length ULIDs, so the lookup is
/// exact); a shorter prefix can open chunks in several repos, so the line says
/// what it established and no more. The prose line keeps the `lives in` needle
/// the `chunk_missing` hook code and existing tests match on; the
/// `fael-elsewhere cwd=<root>` line is the parse contract MCP reads
/// (issue 01M5J6M1) — prose may drift, the machine line may not.
pub(crate) fn message(tok: &str, root: &std::path::Path) -> String {
    let what = if tok.len() == 26 {
        format!("chunk {tok}")
    } else {
        format!("a chunk starting with {tok}")
    };
    format!(
        "rejected: {what} lives in {} — cd {} && fael chunk show {tok}\nfael-elsewhere cwd={}",
        root.display(),
        root.display(),
        root.display(),
    )
}

#[cfg(test)]
mod tests {
    use super::message;
    use std::path::Path;

    #[test]
    fn elsewhere_message_keeps_prose_and_machine_line() {
        let m = message("01M5J6M1000000000000000000", Path::new("/w/other"));
        assert!(m.contains("lives in /w/other"), "{m}");
        assert!(m.contains("fael-elsewhere cwd=/w/other"), "{m}");
        let m = message("01M5J6M1", Path::new("/w/other"));
        assert!(m.contains("a chunk starting with 01M5J6M1 lives in"), "{m}");
        assert!(
            m.lines().any(|l| l
                .strip_prefix("fael-elsewhere cwd=")
                .is_some_and(|c| !c.trim().is_empty())),
            "{m}"
        );
    }
}
