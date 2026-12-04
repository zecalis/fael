//! Fael-owned work context (§5a): `work.json` v1 beside `crew.db` (+ the
//! `runs.jsonl` v1 history shape). Crew writes the run lifecycle; hooks touch
//! only telemetry. Fail-open throughout.

use crate::log::tmp_rename;
use std::path::{Path, PathBuf};

/// The contract file: `<journal>/work.json`, else `<root>/.fael/work.json`.
pub fn work_path(dir: &Path) -> PathBuf {
    dir.join("work.json")
}

// Unknown fields are ignored on read (must-ignore, §5h); new fields stay defaulted.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkRun {
    pub run: String,
    pub chunk: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub scope: Vec<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub worktree: Option<String>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub cost: Option<f64>,
    #[serde(default)]
    pub last_seen: Option<String>,
    #[serde(default)]
    pub touched: Vec<String>,
    #[serde(default)]
    pub doing: Option<String>,
    #[serde(default)]
    pub started: String,
    #[serde(default)]
    pub drift: Option<WorkDrift>,
    #[serde(default)]
    pub notes: Vec<WorkNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkDrift {
    #[serde(default)]
    pub event: String,
    #[serde(default)]
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkNote {
    pub id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub worktree: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkFile {
    #[serde(default = "one")]
    pub v: u8,
    #[serde(default)]
    pub runs: Vec<WorkRun>,
    #[serde(default)]
    pub updated: String,
}

fn one() -> u8 {
    1
}

/// One ended-run history line (§5b), appended by crew at run end.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HistoryRun {
    #[serde(default = "one")]
    pub v: u8,
    pub run: String,
    pub chunk: String,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub started: String,
    #[serde(default)]
    pub ended: String,
    #[serde(default)]
    pub pr: Option<i64>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub after_handoff: bool,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub cost: Option<f64>,
}

fn empty() -> WorkFile {
    WorkFile {
        v: 1,
        runs: vec![],
        updated: String::new(),
    }
}

/// Fail-open read: absent or unparsable = no runs.
pub fn read(dir: &Path) -> WorkFile {
    let Ok(text) = std::fs::read_to_string(work_path(dir)) else {
        return empty();
    };
    serde_json::from_str(&text).unwrap_or_else(|_| empty())
}

fn matches(run: &WorkRun, worktree: &str, session: &str) -> bool {
    run.worktree.as_deref() == Some(worktree)
        || (!session.is_empty() && run.session.as_deref() == Some(session))
}

/// Read → merge → tmp + rename under `work.json.lock`. `f` reports whether it
/// changed anything (else no rewrite). Any IO error = false, never a block.
fn locked_merge(dir: &Path, f: impl FnOnce(&mut WorkFile) -> bool) -> bool {
    let Ok(guard) = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("work.json.lock"))
    else {
        return false;
    };
    let _exclusive = guard.lock().is_ok();
    let mut wf = read(dir);
    if wf.runs.is_empty() && !work_path(dir).exists() {
        return false;
    }
    if !f(&mut wf) {
        return false;
    }
    wf.v = 1;
    wf.updated = crate::rfc3339(crate::now_ms());
    let Ok(bytes) = serde_json::to_vec_pretty(&wf) else {
        return false;
    };
    tmp_rename(&work_path(dir), &bytes).is_ok()
}

// Mirrors `mark_seen`: an RFC3339 session never binds, only `last_seen` moves.
pub fn stamp_seen(dir: &Path, worktree: &str, session: &str, now: &str) -> usize {
    if session.is_empty() {
        return 0;
    }
    let bind = crate::ts_ms(session).is_none();
    let mut n = 0;
    locked_merge(dir, |wf| {
        let mut changed = false;
        for r in &mut wf.runs {
            if !matches(r, worktree, session) {
                continue;
            }
            if bind && r.session.is_none() {
                r.session = Some(session.to_string());
            }
            r.last_seen = Some(now.to_string());
            n += 1;
            changed = true;
        }
        changed
    });
    n
}

// Mirrors `mark_model`: NULL fills only, a start-time hint always wins.
pub fn stamp_model(dir: &Path, worktree: &str, session: &str, model: &str) -> usize {
    if session.is_empty() || model.is_empty() {
        return 0;
    }
    let mut n = 0;
    locked_merge(dir, |wf| {
        let mut changed = false;
        for r in &mut wf.runs {
            if !matches(r, worktree, session) || r.model.is_some() {
                continue;
            }
            r.model = Some(model.to_string());
            n += 1;
            changed = true;
        }
        changed
    });
    n
}

// Mirrors `mark_report`: model overwrites (actual wins), client fills NULL only,
// cost is last-writer-wins; bad tallies dropped; the session column is untouched.
pub fn stamp_report(
    dir: &Path,
    worktree: &str,
    session: &str,
    model: Option<&str>,
    cost: Option<f64>,
    client: Option<&str>,
) -> usize {
    let model = model.filter(|m| !m.is_empty());
    let cost = cost.filter(|c| c.is_finite() && *c >= 0.0);
    let client = client.filter(|c| !c.is_empty());
    if session.is_empty() || (model.is_none() && cost.is_none() && client.is_none()) {
        return 0;
    }
    let mut n = 0;
    locked_merge(dir, |wf| {
        let mut changed = false;
        for r in &mut wf.runs {
            if !matches(r, worktree, session) {
                continue;
            }
            if let Some(m) = model {
                r.model = Some(m.to_string());
            }
            if let Some(c) = cost {
                r.cost = Some(c);
            }
            if r.client.is_none()
                && let Some(c) = client
            {
                r.client = Some(c.to_string());
            }
            n += 1;
            changed = true;
        }
        changed
    });
    n
}

// Mirrors `mark_touched`: `docs/` + shared skipped, deduped, newest last.
// `shared` is the repo's `.fael/shared` prefixes (read by the caller, so this
// core module gains no new `work::` call); `worktree` is the root string runs hold.
pub fn stamp_touched(
    dir: &Path,
    worktree: &str,
    session: &str,
    files: &[String],
    shared: &[String],
) -> usize {
    if session.is_empty() || worktree.is_empty() || files.is_empty() {
        return 0;
    }
    let mut good: Vec<String> = vec![];
    let mut seen_set = std::collections::BTreeSet::new();
    for f in files.iter().map(|f| f.trim()).filter(|f| !f.is_empty()) {
        if f.starts_with("docs/") || shared.iter().any(|s| crate::under(f, s)) {
            continue;
        }
        if seen_set.insert(f.to_string()) {
            good.push(f.to_string());
        }
    }
    if good.is_empty() {
        return 0;
    }
    let mut n = 0;
    let mut done = std::collections::BTreeSet::new();
    locked_merge(dir, |wf| {
        let mut changed = false;
        for (i, r) in wf.runs.iter_mut().enumerate() {
            if !matches(r, worktree, session) || !done.insert(i) {
                continue;
            }
            let mut seen = std::collections::BTreeSet::new();
            r.touched = r
                .touched
                .iter()
                .map(String::as_str)
                .chain(good.iter().map(String::as_str))
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .filter(|l| seen.insert(l.to_string()))
                .map(String::from)
                .collect();
            n += 1;
            changed = true;
        }
        changed
    });
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("fael-workfile-{}", crate::ulid()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn run(run: &str, worktree: &str, session: Option<&str>) -> WorkRun {
        WorkRun {
            run: run.into(),
            chunk: "01M00000000000000000000A1".into(),
            title: "t".into(),
            scope: vec![],
            branch: None,
            base: None,
            worktree: Some(worktree.into()),
            session: session.map(String::from),
            client: None,
            model: None,
            cost: None,
            last_seen: None,
            touched: vec![],
            doing: None,
            started: "2026-01-01T00:00:00Z".into(),
            drift: None,
            notes: vec![],
        }
    }

    fn write(dir: &Path, runs: Vec<WorkRun>) {
        let wf = WorkFile {
            v: 1,
            runs,
            updated: String::new(),
        };
        std::fs::write(work_path(dir), serde_json::to_vec(&wf).unwrap()).unwrap();
    }

    #[test]
    fn absent_or_broken_reads_as_no_runs() {
        let d = dir();
        assert!(read(&d).runs.is_empty());
        std::fs::write(work_path(&d), "{nope").unwrap();
        assert!(read(&d).runs.is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn seen_binds_session_once_and_stamps_last_seen() {
        let d = dir();
        write(&d, vec![run("R1", "/wt", None)]);
        assert_eq!(stamp_seen(&d, "/wt", "ses_1", "2026-02-01T00:00:00Z"), 1);
        let got = read(&d).runs.pop().unwrap();
        assert_eq!(got.session.as_deref(), Some("ses_1"));
        write(&d, vec![run("R1", "/wt", None)]);
        assert_eq!(
            stamp_seen(&d, "/wt", "2026-02-01T00:00:00Z", "2026-02-02T00:00:00Z"),
            1
        );
        let got = read(&d).runs.pop().unwrap();
        assert_eq!(got.session, None, "RFC3339 never binds");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn model_fills_null_only_and_report_overwrites() {
        let d = dir();
        write(&d, vec![run("R1", "/wt", Some("s"))]);
        assert_eq!(stamp_model(&d, "/wt", "s", "m1"), 1);
        assert_eq!(stamp_model(&d, "/wt", "s", "m2"), 0);
        assert_eq!(
            stamp_report(&d, "/wt", "s", Some("m2"), Some(1.5), Some("opencode")),
            1
        );
        let got = &read(&d).runs[0];
        assert_eq!(got.model.as_deref(), Some("m2"));
        assert_eq!(got.cost, Some(1.5));
        assert_eq!(stamp_report(&d, "/wt", "s", None, Some(f64::NAN), None), 0);
        assert_eq!(stamp_report(&d, "/wt", "s", None, None, Some("x")), 1);
        assert_eq!(read(&d).runs[0].client.as_deref(), Some("opencode"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn touched_skips_docs_and_dedupes() {
        let d = dir();
        write(&d, vec![run("R1", "/wt", Some("s"))]);
        let files: Vec<String> = ["a.rs", "docs/b.md", "a.rs"].map(String::from).to_vec();
        assert_eq!(stamp_touched(&d, "/wt", "s", &files, &[]), 1);
        assert_eq!(read(&d).runs[0].touched, vec!["a.rs"]);
        let _ = std::fs::remove_dir_all(d);
    }
}
