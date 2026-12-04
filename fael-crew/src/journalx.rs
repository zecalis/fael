//! Repo paths without the ledger (vendored from fael-core journal/pure for crate-cut).

use std::path::{Path, PathBuf};

use super::state::state_dir;

pub fn git_dir(repo_root: &Path) -> Option<PathBuf> {
    let dot = repo_root.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let body = std::fs::read_to_string(&dot).ok()?;
    let g = body.strip_prefix("gitdir:")?.trim();
    Some(if Path::new(g).is_absolute() {
        PathBuf::from(g)
    } else {
        repo_root.join(g)
    })
}

pub fn head_branch(repo_root: &Path) -> Option<String> {
    let content = std::fs::read_to_string(git_dir(repo_root)?.join("HEAD")).ok()?;
    content
        .strip_prefix("ref:")?
        .trim()
        .strip_prefix("refs/heads/")
        .filter(|b| *b != ".invalid")
        .map(String::from)
}

/// `<common>/fael` — the journal root all worktrees of this clone share.
pub fn journal_root(repo_root: &Path) -> Option<PathBuf> {
    let g = git_dir(repo_root)?;
    let common = if g
        .parent()
        .and_then(|p| p.file_name())
        .is_some_and(|n| n == "worktrees")
    {
        g.parent()?.parent()?.to_path_buf()
    } else {
        g
    };
    Some(common.join("fael"))
}

pub fn in_tmp(p: &Path) -> bool {
    let p = p
        .ancestors()
        .find_map(|a| Some(a.canonicalize().ok()?.join(p.strip_prefix(a).ok()?)))
        .unwrap_or_else(|| p.to_path_buf());
    [std::env::temp_dir(), PathBuf::from("/tmp")]
        .iter()
        .filter_map(|d| d.canonicalize().ok())
        .any(|d| p.starts_with(d))
}

pub fn is_scratch(root: &Path) -> bool {
    in_tmp(root) && !in_tmp(&state_dir())
}

pub fn registered() -> Vec<PathBuf> {
    let text = std::fs::read_to_string(state_dir().join("projects")).unwrap_or_default();
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(PathBuf::from)
        .filter(|p| !is_scratch(p))
        .collect()
}

pub fn main_root_for(root: &Path, journal: Option<&Path>) -> PathBuf {
    journal
        .and_then(Path::parent)
        .filter(|g| g.file_name().is_some_and(|n| n == ".git"))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf())
}
