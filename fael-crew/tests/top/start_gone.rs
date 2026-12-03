//! `chunk start` on a branch whose upstream is gone (a PR merged or closed, the remote
//! branch deleted) refuses for any chunk, with the one retry line (decision 01M8Y1CM);
//! a fresh branch cut from the base starts.

use std::path::Path;
use std::process::Command;

fn fael(dir: &Path, state: &Path, args: &[&str]) -> (bool, String) {
    let o = Command::new(crate::common::fael_bin())
        .args(args)
        .current_dir(dir)
        .env("FAEL_STATE_DIR", state)
        .env_remove("FAEL_DIR")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .output()
        .unwrap();
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    (o.status.success(), all)
}

fn git(dir: &Path, args: &[&str]) {
    let id = ["-c", "user.name=t", "-c", "user.email=t@t"];
    let ok = Command::new("git")
        .args(id)
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

#[test]
fn a_start_on_a_gone_branch_refuses_and_a_fresh_branch_starts() {
    let tmp = std::env::temp_dir().join(format!("fael-start-gone-{}", fael_core::ulid()));
    let (d, state) = (tmp.join("repo"), tmp.join("state"));
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("a.txt"), "base").unwrap();
    git(&d, &["add", "a.txt"]);
    git(&d, &["commit", "-qm", "init"]);
    let o = Command::new(crate::common::fael_bin())
        .args(["chunk", "add", "t", "--brief", "b", "--scope", "a.txt"])
        .current_dir(&d)
        .env("FAEL_STATE_DIR", &state)
        .env_remove("FAEL_DIR")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let uid = String::from_utf8_lossy(&o.stdout).trim().to_string();
    // no chunk ever ran on chore/old: its PR merged and the remote deleted the branch
    git(&d, &["switch", "-q", "-c", "chore/old"]);
    git(&d, &["remote", "add", "origin", "/nonexistent"]);
    git(&d, &["config", "branch.chore/old.remote", "origin"]);
    git(
        &d,
        &["config", "branch.chore/old.merge", "refs/heads/chore/old"],
    );
    let (ok, out) = fael(&d, &state, &["chunk", "start", &uid]);
    assert!(!ok, "{out}");
    assert!(out.contains("branch chore/old"), "{out}");
    assert!(
        out.contains("git fetch --prune && git switch -c <name> origin/main"),
        "{out}"
    );
    // a fresh branch with no upstream is not gone: it starts
    git(&d, &["switch", "-q", "-c", "feat/new", "main"]);
    let (ok, out) = fael(&d, &state, &["chunk", "start", &uid]);
    assert!(ok, "{out}");
    let _ = std::fs::remove_dir_all(&tmp);
}
