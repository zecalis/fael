//! Crew-owned repo resolution + ledger read (crate-cut, contract 5d).
//! Repo discovery is local (walk for `.git`/`.fael`, no spawn); the ledger
//! itself comes only from `fael find --all --json` through the ledger's own
//! binary — crew never opens `.fael/log` or state files.

use std::path::{Path, PathBuf};

use crate::journalx::{git_dir, journal_root};

#[derive(Debug, Clone)]
pub struct MiniCfg {
    pub plan_worktrees: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Repo {
    pub root: PathBuf,
    pub cwd: PathBuf,
    pub fael: PathBuf,
    pub cfg: MiniCfg,
    pub journal: Option<PathBuf>,
}

pub fn repo() -> Result<Repo, String> {
    let cwd = std::env::current_dir()
        .and_then(|d| d.canonicalize())
        .map_err(|e| format!("cwd: {e}"))?;
    repo_at(&cwd)
}

pub fn repo_at(cwd: &Path) -> Result<Repo, String> {
    let cwd = cwd.canonicalize().map_err(|e| format!("cwd: {e}"))?;
    let find = |name: &str| {
        cwd.ancestors()
            .find(|d| d.join(name).exists())
            .map(Path::to_path_buf)
    };
    let root = find(".git")
        .or_else(|| find(".fael"))
        .unwrap_or_else(|| cwd.clone());
    let scratch = std::env::var_os("FAEL_DIR").filter(|d| !d.is_empty());
    let journal = scratch.is_none().then(|| journal_root(&root)).flatten();
    let fael = scratch.map_or_else(|| root.join(".fael"), PathBuf::from);
    let cfg = MiniCfg {
        plan_worktrees: plan_worktrees(&fael),
    };
    Ok(Repo {
        root,
        cwd,
        fael,
        cfg,
        journal,
    })
}

fn plan_worktrees(fael: &Path) -> Option<String> {
    let text = std::fs::read_to_string(fael.join("config.toml")).ok()?;
    let mut in_plan = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_plan = t == "[plan]";
            continue;
        }
        if in_plan && t.starts_with("worktrees") {
            let v = t.split_once('=')?.1.trim().trim_matches('"').trim();
            if v.is_empty() {
                return None;
            }
            return Some(v.to_string());
        }
    }
    None
}

pub fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let (code, out) = git_output(dir, args)?;
    let s = out.trim().to_string();
    (code == Some(0) && !s.is_empty()).then_some(s)
}

pub fn git_output(dir: &Path, args: &[&str]) -> Option<(Option<i32>, String)> {
    let o = crate::gitx::git_cmd()
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    Some((
        o.status.code(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
    ))
}

/// The ledger through `fael find --all --json`: fail-open empty on spawn or
/// parse failure (same as no-crew.db today); a shape mismatch never reads as
/// empty — unparseable lines are skipped, parseable rows are kept.
pub fn read(r: &Repo) -> crate::ledger::Log {
    read_via_find(&r.root, None)
}

fn read_via_find(root: &std::path::Path, files: Option<&[String]>) -> crate::ledger::Log {
    let mut args: Vec<&str> = vec!["find", "--all", "--json"];
    let files_s;
    if let Some(f) = files {
        files_s = f.join(",");
        args.push("--files");
        args.push(&files_s);
    }
    let out = super::fabin::run_find_in(root, &args);
    let mut log = crate::ledger::Log::default();
    let text = match out {
        Ok(t) => t,
        Err(_) => return log,
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(r) = serde_json::from_str::<crate::ledger::Row>(line) {
            if r.id.is_empty() {
                continue;
            }
            if r.reference.is_some() && r.kind.is_empty() {
                log.closes.push(r);
            } else {
                log.rows.push(r);
            }
        }
    }
    log
}

/// Rows for `contract:*` under `scope` (contract 5d).
pub fn read_contracts(root: &std::path::Path, scope: &[String]) -> crate::ledger::Log {
    read_via_find(root, Some(scope))
}

pub fn sibling_suggest(root: &Path, bad: &str) -> Option<String> {
    crate::text::sibling_suggest(root, bad)
}

pub use crate::journalx::head_branch;
