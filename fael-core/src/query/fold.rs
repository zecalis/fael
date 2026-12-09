//! Folding a supersede chain in a `find` list: one fact re-filed N times lists once, on its
//! newest listed version (`render`).

use super::render::Abbrev;
use crate::Row;
use std::collections::{HashMap, HashSet};

/// The superseded rows of a list whose newer version is in the same list: `hidden` are
/// left out, `heads` maps each listed newer version to the ids it folded, newest first.
#[derive(Default)]
pub(super) struct Folds<'a> {
    pub(super) hidden: HashSet<&'a str>,
    pub(super) heads: HashMap<&'a str, Vec<&'a str>>,
}

/// One fact re-filed N times lists as N near-identical lines; a superseded row whose
/// successor chain reaches a row in the same list is folded into that row. Pure on the
/// list: a chain whose newer version is not listed stays as it is.
pub(super) fn fold<'a>(rows: &[&'a Row], successors: &HashMap<&'a str, &'a str>) -> Folds<'a> {
    let listed: HashSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    let mut f = Folds::default();
    for r in rows {
        let mut at = r.id.as_str();
        // a supersede cycle cannot loop here: every hop is a distinct row of the log
        for _ in 0..successors.len() {
            let Some(next) = successors.get(at).copied() else {
                break;
            };
            if listed.contains(next) {
                f.hidden.insert(r.id.as_str());
                f.heads.entry(next).or_default().push(r.id.as_str());
                break;
            }
            at = next;
        }
    }
    // a head folded into a newer listed row hands its own folds on
    let moved: Vec<&str> = f
        .heads
        .keys()
        .copied()
        .filter(|h| f.hidden.contains(h))
        .collect();
    for h in moved {
        let mut at = h;
        while f.hidden.contains(at) {
            at = successors[at];
        }
        let carried = f.heads.remove(h).unwrap_or_default();
        f.heads.entry(at).or_default().extend(carried);
    }
    f.heads
        .values_mut()
        .for_each(|v| v.sort_unstable_by(|a, b| b.cmp(a)));
    f
}

/// `mark` plus `(+N earlier versions, oldest <id>)` when the list folded them into this row.
pub(super) fn folded(mark: &str, earlier: Option<&Vec<&str>>, ab: &Abbrev) -> String {
    match earlier.and_then(|e| e.last().map(|o| (e.len(), o))) {
        Some((1, o)) => format!("{mark} (replaces {})", ab.short(o)),
        Some((n, o)) => format!("{mark} (+{n} earlier versions, oldest {})", ab.short(o)),
        None => mark.to_string(),
    }
}
