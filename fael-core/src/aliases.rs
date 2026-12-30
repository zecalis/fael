//! L2 path aliases — the seam between the log and where files live now.
//! Pure data: core never runs git or touches the disk. The binary fills this
//! from `git log -M` (`.fael/cache/aliases.json`) and from `fael mv` rows,
//! and a future cloud sync can fill it from its own history.
//!
//! A rename only *adds* matches, so a wrong pair pushes one row too many and
//! never hides one. Swapped names (`a↔b`) therefore push both sides.

use crate::{Log, anchor};
use std::collections::{HashMap, HashSet};

/// Old → new path pairs (`(old, new)`), deduped, insertion order.
#[derive(Debug, Default, Clone)]
pub struct Aliases {
    pairs: Vec<(String, String)>,
    /// `old` → its indexes in `pairs`, ascending. A pull asks `current` once per
    /// file a row names; scanning every pair each time grew with both.
    by_old: HashMap<String, Vec<usize>>,
}

impl Aliases {
    /// Build from rename pairs; empties, self-pairs and duplicates fall away.
    pub fn from_pairs(pairs: Vec<(String, String)>) -> Aliases {
        let mut a = Aliases::default();
        a.merge_pairs(&pairs);
        a
    }

    /// `fael mv` aliases live in the log itself (the source of truth — never
    /// the cache). A moved row carries `moved: {from, to}` and no kind/files.
    pub fn from_log(log: &Log) -> Aliases {
        let mut a = Aliases::default();
        for r in &log.rows {
            let got = r
                .extra
                .get("moved")
                .and_then(|m| Some((m.get("from")?.as_str()?, m.get("to")?.as_str()?)));
            if let Some((from, to)) = got
                && !from.is_empty()
                && !to.is_empty()
                && from != to
            {
                a.merge_pairs(&[(from.to_string(), to.to_string())]);
            }
        }
        a
    }

    /// Add pairs, skipping empties, self-pairs and ones already held.
    pub fn merge_pairs(&mut self, pairs: &[(String, String)]) {
        for (o, n) in pairs {
            if o.is_empty() || n.is_empty() || o == n {
                continue;
            }
            let at = self.by_old.entry(o.clone()).or_default();
            if !at.iter().any(|&i| self.pairs[i].1 == *n) {
                at.push(self.pairs.len());
                self.pairs.push((o.clone(), n.clone()));
            }
        }
    }

    /// Where the pairs that move `cur` sit, in insertion order: its own old name,
    /// and (never for an anchor) every directory above it.
    fn moving(&self, cur: &str, anchored: bool) -> Vec<usize> {
        let mut at = self.by_old.get(cur).cloned().unwrap_or_default();
        if !anchored && !self.by_old.is_empty() {
            for (slash, _) in cur.match_indices('/') {
                at.extend(self.by_old.get(&cur[..slash]).into_iter().flatten());
            }
            at.sort_unstable();
        }
        at
    }

    /// `cur` as pair `i` (one of `moving`) renames it.
    fn moved_by(&self, cur: &str, i: usize) -> String {
        let (o, n) = &self.pairs[i];
        format!("{n}{}", &cur[o.len()..])
    }

    /// Add another set's pairs.
    pub fn merge(&mut self, other: &Aliases) {
        self.merge_pairs(&other.pairs);
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Query path → itself plus every past path that became it, following
    /// chains (`a→b→c` queried at `c` gives `[c, b, a]`). Directory queries
    /// map across a renamed directory the same way. Anchors match exactly
    /// only (a ref is opaque, `/` in it is not a directory), and globs pass
    /// through untouched — `find` matches those itself.
    pub fn expand(&self, q: &str) -> Vec<String> {
        self.walk(q, false)
    }

    /// Old paths that became two or more new ones (a file split into modules):
    /// which child a row filed there is about is unknowable, so the push never
    /// inherits across such a parent (`expand_all_unsplit`).
    fn split_parents(&self) -> HashSet<&str> {
        let mut first: Vec<(&str, &str)> = vec![];
        let mut out = HashSet::new();
        for (o, n) in &self.pairs {
            match first.iter().find(|(fo, _)| fo == o) {
                Some((_, fnew)) if fnew != n => {
                    out.insert(o.as_str());
                }
                Some(_) => {}
                None => first.push((o, n)),
            }
        }
        out
    }

    fn walk(&self, q: &str, unsplit: bool) -> Vec<String> {
        if self.pairs.is_empty() {
            return vec![q.to_string()];
        }
        let splits = if unsplit {
            self.split_parents()
        } else {
            HashSet::new()
        };
        let q = q.trim_end_matches('/');
        if q.contains(['*', '?', '[']) {
            return vec![q.to_string()];
        }
        let anchored = anchor(q).is_some();
        let mut seen = HashSet::new();
        let mut out = vec![];
        let mut stack = vec![q.to_string()];
        while let Some(cur) = stack.pop() {
            if !seen.insert(cur.clone()) {
                continue;
            }
            out.push(cur.clone());
            for (o, n) in &self.pairs {
                if splits.contains(o.as_str()) {
                    continue;
                }
                if cur == *n {
                    stack.push(o.clone());
                } else if anchored {
                    // exact only — see above
                } else if under(&cur, n) {
                    // the query sits inside a renamed directory
                    stack.push(format!("{o}{}", &cur[n.len()..]));
                } else if let Some(dir) = under_parent(&cur, n, o) {
                    // the query IS a directory above the new path
                    stack.push(dir);
                }
            }
        }
        out
    }

    /// `expand` over many queries, order kept, duplicates dropped.
    pub fn expand_all(&self, qs: &[String]) -> Vec<String> {
        self.expand_many(qs, false)
    }

    /// `expand_all` that never walks back across a split (`split_parents`):
    /// reading one child does not pull in the rows of its siblings' parent.
    /// A one-to-one rename still resolves. Find keeps `expand_all` — asked
    /// for by name, every row the old path held is wanted.
    pub fn expand_all_unsplit(&self, qs: &[String]) -> Vec<String> {
        self.expand_many(qs, true)
    }

    fn expand_many(&self, qs: &[String], unsplit: bool) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = vec![];
        for q in qs {
            for e in self.walk(q, unsplit) {
                if seen.insert(e.clone()) {
                    out.push(e);
                }
            }
        }
        out
    }

    /// A row's path → itself plus every path it was renamed to, following all
    /// pairs (not just the first match), so a revert `a→b→a` then `a→c`
    /// still reaches `c` whatever order the pairs were cached in.
    pub fn forward(&self, f: &str) -> Vec<String> {
        let anchored = anchor(f).is_some();
        let mut seen = HashSet::new();
        let mut out = vec![];
        let mut stack = vec![f.to_string()];
        while let Some(cur) = stack.pop() {
            if !seen.insert(cur.clone()) {
                continue;
            }
            stack.extend(
                self.moving(&cur, anchored)
                    .into_iter()
                    .map(|i| self.moved_by(&cur, i)),
            );
            out.push(cur);
        }
        out
    }

    /// A row's path → where it lives now (`None` = no rename known, or the
    /// renames cycle so there is no single answer). Follows chains to the end.
    pub fn current(&self, f: &str) -> Option<String> {
        let anchored = anchor(f).is_some();
        let mut cur = f.to_string();
        let mut visited = HashSet::from([cur.clone()]);
        loop {
            let first = self.moving(&cur, anchored).first().copied();
            match first.map(|i| self.moved_by(&cur, i)) {
                None => return if cur == f { None } else { Some(cur) },
                Some(nx) => {
                    if !visited.insert(nx.clone()) {
                        return None; // a↔b: no single answer
                    }
                    cur = nx;
                }
            }
        }
    }

    /// Paths an open row names that resolve nowhere on disk, even through
    /// this set — the candidates `fael mv` and the uncommitted-move scan
    /// check. Anchors never count (they are not paths), nor do closed or
    /// superseded rows, nor paths a known rename already resolves.
    pub fn missing(&self, root: &std::path::Path, log: &Log) -> Vec<String> {
        let hide: HashSet<&str> = crate::closed(log)
            .union(&crate::superseded(log))
            .copied()
            .collect();
        let mut seen = HashSet::new();
        let mut out = vec![];
        for r in &log.rows {
            if hide.contains(r.id.as_str()) || is_alias_row(r) {
                continue;
            }
            for f in &r.files {
                if anchor(f).is_some() || !seen.insert(f.clone()) {
                    continue;
                }
                if self.forward(f).iter().all(|p| !root.join(p).exists()) {
                    out.push(f.clone());
                }
            }
        }
        out
    }
}

/// `path` is strictly inside directory `dir` (`dir/x`, never `dir` itself and
/// never `dir2/x` — the `/` boundary matters).
fn under(path: &str, dir: &str) -> bool {
    path.len() > dir.len() && path.starts_with(dir) && path.as_bytes()[dir.len()] == b'/'
}

/// The query is a parent directory of the new path: derive the matching old
/// directory, but only when the old file ends with the same rest (a pure
/// directory move — a file that also changed name says nothing about its
/// neighbours). `cur = "src/new"`, `(o, n) = ("src/old/x.rs", "src/new/x.rs")`
/// → `Some("src/old")`.
fn under_parent(cur: &str, n: &str, o: &str) -> Option<String> {
    if !under(n, cur) {
        return None;
    }
    let rest = &n[cur.len()..]; // starts with '/'
    o.strip_suffix(rest).map(String::from)
}

/// A moved row (`moved`, no kind) is an alias carrier, never a result —
/// readers that don't know it must skip it (format.md §Readers).
pub fn is_alias_row(r: &crate::Row) -> bool {
    r.extra.contains_key("moved")
}

/// A carrier row (no kind, no files) is never a result — it moves no finding
/// and holds no topic, so lists show nothing for it (format.md §Readers).
/// A legacy row without `files` still carries a `kind` and stays a result;
/// close rows ride the `.close.jsonl` stream, not the row stream, and still
/// hide what they name. Moved rows are carriers too — this rule is the
/// general one, `moved` the match old readers already know.
pub fn is_carrier_row(r: &crate::Row) -> bool {
    r.kind.is_empty() && r.files.is_empty()
}
