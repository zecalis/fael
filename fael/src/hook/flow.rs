//! Flow inputs for `fael stats` (PLAN-fael-flow chunk f1): this clone's runs
//! from the fael-owned work context (§5b: `runs.jsonl` history plus the live
//! runs in `work.json`) and its merged PRs from `gh` plus `git log`. Both
//! readers live here so `usage.rs` stays under the file-size cap; core joins
//! them (pure) in `fael-core::stats::flow`.

use crate::core;

/// Ended runs, then live ones. A live run has no end, no PR, and no
/// hand-off facts yet (crew computes those at run end).
fn all_runs() -> Vec<core::work_read::HistoryRun> {
    let Ok(r) = crate::repo() else { return vec![] };
    let dir = r.work_dir();
    let live = core::work_file::read(dir)
        .runs
        .into_iter()
        .map(|w| core::work_read::HistoryRun {
            v: 1,
            run: w.run,
            chunk: w.chunk,
            plan: None,
            session: w.session,
            started: w.started,
            ended: String::new(),
            pr: None,
            branch: w.branch,
            base: w.base,
            after_handoff: false,
            done: false,
            client: w.client,
            model: w.model,
            cost: w.cost,
        });
    core::work_read::history(dir)
        .into_iter()
        .chain(live)
        .collect()
}

/// One run for the stats flow join — the caller converts the stored RFC 3339
/// times to ms, so core stays string-free.
pub(crate) fn runs() -> Vec<core::stats::FlowRun> {
    all_runs()
        .into_iter()
        .map(|r| core::stats::FlowRun {
            started_ms: core::ts_ms(&r.started),
            ended_ms: core::ts_ms(&r.ended),
            pr: r.pr,
            chunk: r.chunk,
            session: r.session,
            after_handoff: r.after_handoff,
            done: r.done,
        })
        .collect()
}

/// Merged PRs on this clone's default branch: the shared `gh` PR list plus the
/// squash subjects in `git log` (`(#N)` + committer date) — matched by PR
/// number only, never a sha. `gh` failing leaves the `git log` fallback;
/// both failing leaves none (spans shrink, never impute). The `gh` half is
/// cached per process (issue 01M5F53Y): repeated `stats` in one run share
/// the one network call.
pub(crate) fn merges(since_ms: Option<i64>) -> Vec<core::stats::FlowMerge> {
    let Ok(r) = crate::repo() else { return vec![] };
    let root = &r.root;
    let mut out: Vec<core::stats::FlowMerge> = vec![];
    for (n, at) in gh_merged(root) {
        out.push(core::stats::FlowMerge {
            number: n,
            at_ms: at,
        });
    }
    let branch = crate::maintain::default_branch(root);
    let since = since_ms.map(|ms| format!("--since={}", core::rfc3339(ms.max(0) as u64)));
    let log = |r: &str| {
        let mut a: Vec<&str> = vec!["log", r, "--no-merges", "--format=%s%x1f%b%x1f%cI%x1e"];
        if let Some(s) = since.as_deref() {
            a.push(s);
        }
        crate::git(root, &a)
    };
    // the fetched base first, else the local one
    let text = log(&format!("origin/{branch}"))
        .or_else(|| log(&branch))
        .unwrap_or_default();
    for c in text.split('\x1e') {
        let mut parts = c.trim().split('\x1f');
        let (Some(subject), Some(body), Some(at)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Some(ms) = core::ts_ms(at.trim()) else {
            continue;
        };
        let text = format!("{subject}\n{body}");
        for cite in core::stats::pr_cites(&text) {
            if let Ok(n) = cite[2..cite.len() - 1].parse::<i64>() {
                out.push(core::stats::FlowMerge {
                    number: n,
                    at_ms: ms,
                });
            }
        }
    }
    out
}

/// Model/cost attribution for `fael stats` (chunk stats-unknown): this
/// clone's runs as `(client, model, cost)` — the caller joins them (pure) in
/// `fael-core::stats::models`. Same files as `runs()`; none reads empty.
pub(crate) fn attribution() -> Vec<core::stats::ModelRun> {
    all_runs()
        .into_iter()
        .map(|r| core::stats::ModelRun {
            client: r.client,
            model: r.model,
            cost: r.cost,
        })
        .collect()
}

/// Merged PRs as `(number, merged_at_ms)`, read off the one shared `gh pr
/// list` (`maintain::gh_prs`, also behind doctor). Empty when `gh` is missing
/// or fails — the `git log` fallback in `merges` still applies.
fn gh_merged(root: &std::path::Path) -> Vec<(i64, i64)> {
    let Some(json) = crate::maintain::gh_prs(root) else {
        return vec![];
    };
    crate::maintain::merged_times(&json)
}

/// `gh`'s raw list for `args`, kept on disk next to `usage.jsonl` for `GH_TTL`:
/// the network call is most of `stats --json` (~3 s of ~7 s) and a board
/// refreshes it every few seconds. First line = the clone it was read for.
pub(crate) fn gh_raw(root: &std::path::Path, name: &str, args: &[&str]) -> Option<Vec<u8>> {
    const GH_TTL: std::time::Duration = std::time::Duration::from_secs(600);
    let file = super::usage_files::live().with_file_name(name);
    let head = format!("{}\n", root.display());
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < GH_TTL);
    if fresh
        && let Ok(cached) = std::fs::read(&file)
        && let Some(body) = cached.strip_prefix(head.as_bytes())
    {
        return Some(body.to_vec());
    }
    let out = std::process::Command::new("gh")
        .args(args)
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    // a failed write only costs the next call a refetch
    let _ = std::fs::write(&file, [head.as_bytes(), &out.stdout].concat());
    Some(out.stdout)
}
