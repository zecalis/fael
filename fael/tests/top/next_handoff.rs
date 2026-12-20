//! `fael next` leaves another branch's hand-off alone: it is that branch's
//! state to resume, not free work. Its own branch's, a branchless one, one
//! addressed to the reader and any plain issue stay claimable.

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(d: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(args)
        .current_dir(d)
        .status()
        .unwrap();
    assert!(st.success(), "git {args:?}");
}

fn fael(d: &Path, args: &[&str]) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_fael"))
        .args(args)
        .current_dir(d)
        .env("FAEL_STATE_DIR", d.join("state"))
        .output()
        .unwrap();
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (o.status.success(), s(&o.stdout), s(&o.stderr))
}

fn repo() -> PathBuf {
    let d = std::env::temp_dir().join(format!("fael-next-{}", fael_core::ulid()));
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(d.join("src/a.rs"), "//\n").unwrap();
    git(&d, &["init", "-q", "-b", "feat/one"]);
    git(&d, &["config", "user.name", "Test User"]);
    git(&d, &["config", "user.email", "t@example.com"]);
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "init"]);
    d
}

fn file(d: &Path, kind: &str, text: &str, extra: &[&str]) -> String {
    let mut a = vec!["add", kind, text, "--files", "src/a.rs", "--force"];
    a.extend(extra);
    let (ok, out, err) = fael(d, &a);
    assert!(ok, "{err}");
    out.split_whitespace().next().unwrap().to_string()
}

const H: &[&str] = &["--key", "demo:handoff"];

/// A hand-off todo filed on `feat/other`, with the session back on `feat/one`.
fn elsewhere(d: &Path, extra: &[&str]) -> String {
    git(d, &["switch", "-q", "-c", "feat/other"]);
    let id = file(d, "todo", "other branch hand-off", &[H, extra].concat());
    git(d, &["switch", "-q", "feat/one"]);
    id
}

#[test]
fn next_skips_a_handoff_filed_on_another_branch() {
    let d = repo();
    elsewhere(&d, &[]);
    let (ok, _, err) = fael(&d, &["next"]);
    assert!(!ok && err.contains("no ready issue or todo"), "{err}");
    // a plain issue from the same branch is still free work
    file(&d, "issue", "free work", &[]);
    git(&d, &["switch", "-q", "feat/one"]);
    let (ok, out, err) = fael(&d, &["next"]);
    assert!(ok && out.contains("free work"), "{out}{err}");
}

#[test]
fn next_takes_a_handoff_of_its_own_branch() {
    let d = repo();
    let id = file(&d, "todo", "own hand-off", H);
    let (ok, out, err) = fael(&d, &["next"]);
    assert!(ok && out.starts_with(&id), "{out}{err}");
}

#[test]
fn next_takes_a_handoff_addressed_to_the_reader() {
    let d = repo();
    // the test user's writer id is test-user-<hash>: `--to test-user` reaches it
    elsewhere(&d, &["--to", "test-user"]);
    let (ok, out, err) = fael(&d, &["next"]);
    assert!(ok && out.contains("other branch hand-off"), "{out}{err}");
}

#[test]
fn next_takes_a_handoff_with_no_branch() {
    let d = repo();
    git(&d, &["switch", "-q", "--detach"]);
    file(&d, "todo", "branchless hand-off", H);
    git(&d, &["switch", "-q", "feat/one"]);
    let (ok, out, err) = fael(&d, &["next"]);
    assert!(ok && out.contains("branchless hand-off"), "{out}{err}");
}
