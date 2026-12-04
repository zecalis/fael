//! start-begins: `chunk start` on a branch whose upstream is gone cuts its own
//! branch from `origin/HEAD` and starts there — no refuse, no `--force`.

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

fn branch(dir: &Path) -> String {
    let o = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

#[test]
fn a_start_on_a_gone_branch_cuts_its_own_branch_and_starts() {
    let tmp = std::env::temp_dir().join(format!("fael-start-gone-{}", fael_crew::ids::ulid()));
    let (origin, d, state) = (tmp.join("origin"), tmp.join("repo"), tmp.join("state"));
    std::fs::create_dir_all(&d).unwrap();
    git(&tmp, &["init", "-q", "--bare", "origin"]);
    let origin = origin.canonicalize().unwrap();
    let d = d.canonicalize().unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("a.txt"), "base").unwrap();
    git(&d, &["add", "a.txt"]);
    git(&d, &["commit", "-qm", "init"]);
    // git on Windows rejects the `\\?\` verbatim prefix `canonicalize` adds.
    let origin_arg = origin.to_string_lossy().replacen(r"\\?\", "", 1);
    git(&d, &["remote", "add", "origin", &origin_arg]);
    git(&d, &["push", "-q", "-u", "origin", "main"]);
    git(&d, &["update-ref", "refs/remotes/origin/main", "main"]);
    git(
        &d,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let o = Command::new(crate::common::fael_bin())
        .args(["chunk", "add", "t", "--brief", "b", "--scope", "a.txt"])
        .current_dir(&d)
        .env("FAEL_STATE_DIR", &state)
        .env_remove("FAEL_DIR")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let uid = String::from_utf8_lossy(&o.stdout).trim().to_string();
    // its PR merged and the remote branch deleted: the checkout's upstream is gone
    git(&d, &["switch", "-q", "-c", "chore/old"]);
    git(&d, &["push", "-q", "-u", "origin", "chore/old"]);
    git(&d, &["push", "-q", "origin", "--delete", "chore/old"]);
    git(&d, &["fetch", "-q", "--prune"]);
    // a fresh branch with no upstream is not gone: it starts without a cut
    git(&d, &["switch", "-q", "-c", "feat/new", "main"]);
    let (ok, out) = fael(&d, &state, &["chunk", "start", &uid]);
    assert!(ok, "{out}");
    assert!(out.contains("started"), "{out}");
    assert_eq!(branch(&d), "feat/new");
    // back on the gone branch: start cuts its own branch from origin/HEAD
    git(&d, &["switch", "-q", "chore/old"]);
    let (ok, out) = fael(&d, &state, &["chunk", "start", &uid, "--session", "S2"]);
    assert!(ok, "{out}");
    assert!(out.contains("started"), "{out}");
    let now = branch(&d);
    assert_ne!(now, "chore/old", "cut its own branch: {out}");
    assert!(!now.is_empty() && now != "HEAD", "{out}");
    let _ = std::fs::remove_dir_all(&tmp);
}
