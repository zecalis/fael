//! Drifted-row signals over the JSON ledger (vendored from fael-core drift
//! for crate-cut): same git-log math, open rows from `state`, anchors skipped.

use std::collections::HashSet;
use std::path::Path;

use crate::ledger::{Log, Row, is_anchor};
use crate::state::state_dir;

const DRIFT_COMMITS: usize = 10;

pub fn ids(log: &Log, root: &Path) -> HashSet<String> {
    drifted(log, root)
        .into_iter()
        .map(|(_, r)| r.id.clone())
        .collect()
}

fn open_rows(log: &Log) -> Vec<(&Row, i64)> {
    log.rows
        .iter()
        .filter(|r| r.is_open())
        .filter_map(|r| Some((r, crate::ids::ts_ms(&r.ts)?)))
        .filter(|(r, _)| r.files.iter().any(|f| !is_anchor(f)))
        .collect()
}

fn drifted<'a>(log: &'a Log, root: &Path) -> Vec<(usize, &'a Row)> {
    let rows = open_rows(log);
    let Some(oldest) = rows.iter().map(|(_, ms)| *ms).min() else {
        return vec![];
    };
    let since = format!("@{}", oldest / 1000);
    let Some(out) = log_out(root, &since) else {
        return vec![];
    };
    let commits = parse(&out);
    rows
        .into_iter()
        .map(|(r, ms)| (moved(r, ms, &commits), r))
        .filter(|(n, _)| *n >= DRIFT_COMMITS)
        .collect()
}

fn log_out(root: &Path, since: &str) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let head = crate::repox::git(root, &["rev-parse", "HEAD"])?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    root.hash(&mut h);
    let file = state_dir().join(format!("drift-{:x}.txt", h.finish()));
    let key = format!("{head} {since}\n");
    if let Ok(cached) = std::fs::read_to_string(&file)
        && let Some(body) = cached.strip_prefix(&key)
    {
        return Some(body.to_string());
    }
    let out = crate::repox::git(
        root,
        &[
            "log",
            "--format=%x01%ct",
            "--name-only",
            "--since",
            since,
            "HEAD",
        ],
    )?;
    let _ = std::fs::write(&file, format!("{key}{out}"));
    Some(out)
}

fn parse(out: &str) -> Vec<(i64, Vec<&str>)> {
    out.split('\u{1}')
        .filter_map(|block| {
            let mut lines = block.lines().map(str::trim).filter(|l| !l.is_empty());
            let ct = lines.next()?.parse().ok()?;
            Some((ct, lines.collect()))
        })
        .collect()
}

fn moved(r: &Row, birth_ms: i64, commits: &[(i64, Vec<&str>)]) -> usize {
    let mut files: Vec<&str> = r
        .files
        .iter()
        .filter(|f| !is_anchor(f))
        .map(|f| f.trim_end_matches('/'))
        .collect();
    let is_doc = |f: &&str| f.ends_with(".md");
    if files.iter().any(|f| !is_doc(f)) {
        files.retain(|f| !is_doc(f));
    }
    let hits = |p: &str| {
        files
            .iter()
            .any(|f| p == *f || p.strip_prefix(f).is_some_and(|t| t.starts_with('/')))
    };
    commits
        .iter()
        .filter(|(ct, paths)| *ct >= birth_ms / 1000 && paths.iter().any(|p| hits(p)))
        .count()
}

pub fn detail(log: &Log, root: &Path) -> Vec<(Row, String, usize, usize)> {
    let rows = open_rows(log);
    let Some(oldest) = rows.iter().map(|(_, ms)| *ms).min() else {
        return vec![];
    };
    let since = format!("@{}", oldest / 1000);
    let Some(out) = log_out(root, &since) else {
        return vec![];
    };
    let commits = parse(&out);
    let mut out = vec![];
    for (r, ms) in rows {
        let mut files: Vec<&str> = r
            .files
            .iter()
            .filter(|f| !is_anchor(f))
            .map(|f| f.trim_end_matches('/'))
            .collect();
        if files.iter().any(|f| !f.ends_with(".md")) {
            files.retain(|f| !f.ends_with(".md"));
        }
        let mut per: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut total = 0;
        for (ct, paths) in &commits {
            if *ct < ms / 1000 {
                continue;
            }
            let mut hit: Vec<&str> = vec![];
            for p in paths {
                if files
                    .iter()
                    .any(|f| *p == *f || p.strip_prefix(f).is_some_and(|t| t.starts_with('/')))
                {
                    hit.push(p);
                }
            }
            if hit.is_empty() {
                continue;
            }
            total += 1;
            for p in hit {
                *per.entry(p.to_string()).or_default() += 1;
            }
        }
        if total < DRIFT_COMMITS {
            continue;
        }
        let (top, n) = per
            .into_iter()
            .max_by_key(|(_, n)| *n)
            .map(|(f, n)| (f.to_string(), n))
            .unwrap_or_default();
        let top = if top.is_empty() {
            r.files.first().cloned().unwrap_or_default()
        } else {
            top
        };
        out.push(((r).clone(), top, n, total));
    }
    out.sort_by_key(|(_, _, _, total)| std::cmp::Reverse(*total));
    out
}
