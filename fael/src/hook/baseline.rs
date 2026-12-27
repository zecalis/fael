//! Which rows were already dormant when the session began. The edit hook runs after the
//! write, so an edit of a row's only stamped file makes the row read dormant before the
//! push selects rows: a one-file decision was never said at all (issue 01MAV32N). A row is
//! kept from the push only when it was dormant before this session, so its own edits (or a
//! row filed since) never hide one. Session start computes that set anyway and leaves it in
//! the `.started` file; no file (no session start seen here) keeps the check on disk alone.

use super::changed::{Blobs, PUSH_MAX_BYTES, dormant};
use super::protocol::Ctx;
use super::state::started_path;
use crate::core;
use std::collections::HashSet;
use std::path::Path;

/// First line of the file. An older fael left it empty, which is no set, not an empty one.
const HEAD: &str = "dormant\n";

/// Leave the dormant ids, one per line under `HEAD`. `again`: the same session went on after a compact or
/// a clear, so the set from its first start stands.
pub(super) fn mark_started(session: &str, root: &Path, ids: &HashSet<String>, again: bool) {
    let p = started_path(session, root);
    if session.is_empty() {
        return;
    }
    let kept = again
        .then(|| std::fs::read_to_string(&p).ok())
        .flatten()
        .filter(|s| s.starts_with(HEAD));
    if p.parent()
        .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
    {
        // written again even when kept: the file's mtime says the session is alive (`session_env`)
        let list = || ids.iter().map(|i| format!("{i}\n")).collect::<String>();
        let body = kept.unwrap_or_else(|| format!("{HEAD}{}", list()));
        let _ = std::fs::write(p, body);
    }
}

/// True for a row the push skips: dormant now, and already so when the session began.
pub(super) fn asleep<'a>(
    c: &'a Ctx,
    al: &'a core::Aliases,
    blobs: &'a mut Blobs,
) -> impl FnMut(&core::Row) -> bool + 'a {
    let before: Option<HashSet<String>> = (!c.session.is_empty())
        .then(|| std::fs::read_to_string(started_path(&c.session, &c.repo.root)).ok())
        .flatten()
        .and_then(|s| Some(s.strip_prefix(HEAD)?.lines().map(String::from).collect()));
    move |r| {
        before.as_ref().is_none_or(|b| b.contains(&r.id))
            && dormant(r, &c.repo.root, al, blobs, PUSH_MAX_BYTES)
    }
}
