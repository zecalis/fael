//! start-begins: a fresh `chunk start` cuts its own branch from `origin/HEAD`
//! and records a matching checkout/run; a same-session retry resumes the
//! recorded seat; joint modes seat per mode; a rejected start changes nothing.

use std::path::{Path, PathBuf};
use std::process::Command;

fn fael(dir: &Path, args: &[&str]) -> (bool, String, String) {
    let o = Command::new(crate::common::fael_bin())
        .args(args)
        .current_dir(dir)
        .env("FAEL_STATE_DIR", dir.join("state"))
        .env_remove("FAEL_DIR")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("FAEL_SESSION")
        .env_remove("CODEX_THREAD_ID")
        .output()
        .unwrap();
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (o.status.success(), s(&o.stdout), s(&o.stderr))
}

fn git(d: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(d)
        .status()
        .unwrap();
    assert!(st.success(), "git {args:?}");
}

fn out(d: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(args)
        .current_dir(d)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}");
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A repo with a bare origin, `main` pushed and `origin/HEAD` set; returns (repo, state).
fn repo() -> (PathBuf, PathBuf) {
    let tmp = std::env::temp_dir().join(format!("fael-start-branch-{}", fael_crew::ids::ulid()));
    let (origin, d, state) = (tmp.join("origin"), tmp.join("repo"), tmp.join("state"));
    std::fs::create_dir_all(&d).unwrap();
    git(&tmp, &["init", "-q", "--bare", "origin"]);
    let (origin, d) = (origin.canonicalize().unwrap(), d.canonicalize().unwrap());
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
    (d, state)
}

fn add(d: &Path, title: &str) -> String {
    let (ok, uid, err) = fael(d, &["chunk", "add", title, "--brief", "b"]);
    assert!(ok, "{err}");
    uid.trim().to_string()
}

fn start(d: &Path, uid: &str, extra: &[&str]) -> (bool, String, String) {
    let args = [&["chunk", "start", uid][..], extra].concat();
    fael(d, &args)
}

/// `chunk status` seat line: `(branch, base8, worktree)` for the running side.
fn seat(d: &Path, uid: &str) -> (String, String, String) {
    let (ok, stdout, err) = fael(d, &["chunk", "status", uid]);
    assert!(ok, "{err}");
    let line = stdout
        .lines()
        .find(|l| l.trim_start().starts_with("branch "))
        .unwrap_or_default()
        .to_string();
    let mut branch = String::new();
    let mut base = String::new();
    let mut wt = String::new();
    for (i, tok) in line.split_whitespace().enumerate() {
        match i {
            1 => branch = tok.to_string(),
            3 => base = tok.to_string(),
            5 => wt = tok.to_string(),
            _ => {}
        }
    }
    assert!(!branch.is_empty(), "no seat line: {stdout}");
    (branch, base, wt)
}

fn head(d: &Path) -> (String, String) {
    (
        out(d, &["rev-parse", "--abbrev-ref", "HEAD"]),
        out(d, &["rev-parse", "HEAD"]),
    )
}

/// The run's recorded seat via `chunk show --json` (board run), not the checkout.
fn run_seat(d: &Path, uid: &str) -> (String, String) {
    let (ok, stdout, err) = fael(d, &["chunk", "show", uid, "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let branch = v["run"]["branch"].as_str().unwrap_or("-").to_string();
    let wt = v["run"]["worktree"].as_str().unwrap_or("-").to_string();
    (branch, wt)
}

/// Fresh starts from a foreign branch, the base and detached HEAD all land on
/// an owned branch from `origin/HEAD`, with checkout and run in agreement.
#[test]
fn fresh_starts_cut_their_own_branch_with_a_matching_run() {
    let (d, _) = repo();
    // another chunk's finished branch: foreign to the next start
    let a = add(&d, "A");
    let (ok, _, err) = start(&d, &a, &[]);
    assert!(ok, "{err}");
    let (branch_a, _, _) = seat(&d, &a);
    assert_ne!(branch_a, "main", "fresh start leaves the base");
    git(&d, &["switch", "-q", "main"]);
    // from the base itself: never stays on it
    let b = add(&d, "B");
    let (ok, stdout, err) = start(&d, &b, &[]);
    assert!(ok, "{err}");
    assert!(stdout.contains("started"), "{stdout}");
    let (br, _, _) = seat(&d, &b);
    let (hb, _) = head(&d);
    assert_eq!(br, hb, "run branch is the checkout");
    assert_ne!(hb, "main", "not the base");
    // from detached HEAD: also cuts its own
    git(&d, &["switch", "-q", "--detach", "HEAD"]);
    let c = add(&d, "C");
    let (ok, _, err) = start(&d, &c, &[]);
    assert!(ok, "{err}");
    let (br, _, _) = seat(&d, &c);
    let (hb, _) = head(&d);
    assert_eq!(br, hb);
    assert_ne!(hb, "HEAD", "no longer detached");
    // from the other chunk's branch: a different owned branch, same base
    git(&d, &["switch", "-q", &branch_a]);
    let e = add(&d, "E");
    let (ok, _, err) = start(&d, &e, &[]);
    assert!(ok, "{err}");
    let (br_e, _, _) = seat(&d, &e);
    assert_ne!(br_e, branch_a, "never inherits another chunk's branch");
    assert_eq!(br_e, head(&d).0);
}

/// Same-session retry resumes the recorded run and base even when the upstream
/// is gone; a moved checkout fails with the recorded seat and changes nothing.
#[test]
fn same_session_resume_survives_a_gone_upstream_and_names_a_moved_checkout() {
    let (d, _) = repo();
    let u = add(&d, "U");
    let (ok, first, err) = start(&d, &u, &["--session", "S1"]);
    assert!(ok, "{err}");
    let run = first
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .nth(2)
        .unwrap_or_default()
        .to_string();
    assert!(!run.is_empty(), "{first}");
    // the branch's PR merges: upstream gone, the retry still resumes
    let (br, _, _) = seat(&d, &u);
    git(&d, &["push", "-q", "-u", "origin", &br]);
    git(&d, &["push", "-q", "origin", "--delete", &br]);
    git(&d, &["fetch", "-q", "--prune"]);
    let (ok, second, err) = start(&d, &u, &["--session", "S1"]);
    assert!(ok, "{err}");
    assert!(
        second.contains("(resumed)") && second.contains(&run),
        "{second}"
    );
    // a moved checkout: failure names the recorded seat, checkout and run untouched
    git(&d, &["switch", "-q", "-c", "elsewhere", "main"]);
    let before = head(&d);
    let (ok, _, err) = start(&d, &u, &["--session", "S1"]);
    assert!(!ok, "moved checkout must fail");
    assert!(err.contains(&run) && err.contains(&br), "{err}");
    assert_eq!(head(&d), before, "checkout unchanged");
    // back on the recorded seat: the same run resumes, no new run row
    git(&d, &["switch", "-q", &br]);
    let (ok, third, err) = start(&d, &u, &["--session", "S1"]);
    assert!(ok, "{err}");
    assert!(third.contains(&run), "same live R: {third}");
}

/// A blocked chunk never mints a run past a cut: the checkout is restored.
#[test]
fn a_blocked_start_restores_the_checkout_and_writes_no_run() {
    let (d, _) = repo();
    let a = add(&d, "A");
    let b = add(&d, "B");
    let (ok, _, err) = fael(&d, &["chunk", "after", &b, &a, "needs a first"]);
    assert!(ok, "{err}");
    git(&d, &["switch", "-q", "-c", "mine", "main"]);
    let (ok, _, err) = start(&d, &b, &[]);
    assert!(!ok, "blocked starts fail");
    assert!(err.contains("blocked") || err.contains("after"), "{err}");
    assert_eq!(head(&d).0, "mine", "cut restored");
}

/// Joint seats: pair joins the partner, lane/stack/follow keep their own, and
/// `--no-worktree` touches no checkout. Each mode gets a fresh live partner —
/// a start in this single checkout otherwise orphans the previous live run.
#[test]
fn joint_modes_seat_per_mode_and_no_worktree_touches_nothing() {
    let (d, _) = repo();
    // a fresh live partner on its own branch
    let partner = || {
        git(
            &d,
            &[
                "switch",
                "-q",
                "-c",
                &format!("p-{}", fael_crew::ids::ulid().to_lowercase()),
                "main",
            ],
        );
        let u = add(&d, "P");
        let (ok, _, err) = start(&d, &u, &[]);
        assert!(ok, "{err}");
        let (br, _) = run_seat(&d, &u);
        assert_eq!(br, head(&d).0);
        (u, br)
    };
    // pair: the joiner's run sits in the partner's seat, caller checkout untouched
    let (a, _br_a) = partner();
    git(&d, &["switch", "-q", "-c", "caller", "main"]);
    let caller = head(&d).0;
    let b = add(&d, "B");
    let (ok, stdout, err) = start(&d, &b, &["--with", &a, "--as", "pair"]);
    assert!(ok, "{err}");
    assert!(stdout.contains("pair"), "{stdout}");
    assert_eq!(head(&d).0, caller, "pair never switches the caller");
    assert_eq!(
        run_seat(&d, &b),
        run_seat(&d, &a),
        "pair joins the partner seat"
    );
    // lane: its own branch from the base, never the partner's
    let (a2, br_a2) = partner();
    git(&d, &["switch", "-q", "-c", "lane-caller", "main"]);
    let c = add(&d, "C");
    let (ok, stdout, err) = start(&d, &c, &["--with", &a2, "--as", "lane"]);
    assert!(ok, "{err}");
    assert!(stdout.contains("lane"), "{stdout}");
    let (br_c, _) = run_seat(&d, &c);
    assert_ne!(br_c, br_a2, "lane keeps its own branch");
    assert_eq!(br_c, head(&d).0, "lane run matches its checkout");
    // stack: cut from the partner tip when the caller sits on the base
    let (a3, br_a3) = partner();
    git(&d, &["switch", "-q", "main"]);
    let e = add(&d, "E");
    let tip_before = out(&d, &["rev-parse", &br_a3]);
    let (ok, stdout, err) = start(&d, &e, &["--with", &a3, "--as", "stack"]);
    assert!(ok, "{err}");
    assert!(stdout.contains("stack"), "{stdout}");
    let (br_e, _) = run_seat(&d, &e);
    assert_ne!(br_e, "main", "stack leaves the base");
    assert_ne!(br_e, br_a3, "stack owns its branch, not the partner's");
    assert_eq!(br_e, head(&d).0);
    assert!(
        out(&d, &["merge-base", "--is-ancestor", &tip_before, "HEAD"]).is_empty(),
        "stack HEAD contains the partner tip"
    );
    assert_eq!(
        out(&d, &["rev-parse", &br_a3]),
        tip_before,
        "partner tip untouched"
    );
    // follow: read-only, its own seat — never inherits the partner branch
    let (a4, br_a4) = partner();
    git(&d, &["switch", "-q", "-c", "follow-caller", "main"]);
    let f = add(&d, "F");
    let (ok, stdout, err) = start(&d, &f, &["--with", &a4, "--as", "follow"]);
    assert!(ok, "{err}");
    assert!(stdout.contains("follow"), "{stdout}");
    let (br_f, _) = run_seat(&d, &f);
    assert_eq!(br_f, "follow-caller");
    assert_ne!(br_f, br_a4);
    // --no-worktree: the checkout never moves
    let before = head(&d);
    let g = add(&d, "G");
    let (ok, _, err) = start(&d, &g, &["--no-worktree"]);
    assert!(ok, "{err}");
    assert_eq!(head(&d), before, "no git touch");
    let (br_g, wt_g) = run_seat(&d, &g);
    assert!(br_g == "-" || br_g.is_empty(), "no branch: {br_g}");
    assert!(wt_g == "-" || wt_g.is_empty(), "no worktree: {wt_g}");
}

/// A caller-cut branch at the base is kept (no suffix pile-up); dirty work the
/// switch permits rides along to the new branch.
#[test]
fn a_usable_caller_branch_is_kept_and_dirty_rides_along() {
    let (d, _) = repo();
    let (ok, uid, err) = fael(
        &d,
        &["chunk", "add", "Keep", "--brief", "b", "--label", "keep1"],
    );
    assert!(ok, "{err}");
    let u = uid.trim().to_string();
    git(&d, &["switch", "-q", "-c", "keep1", "main"]);
    let (ok, _, err) = start(&d, &u, &[]);
    assert!(ok, "{err}");
    assert_eq!(run_seat(&d, &u).0, "keep1", "kept, not suffixed");
    let suffix = Command::new("git")
        .args(["rev-parse", "--verify", "refs/heads/keep1-2"])
        .current_dir(&d)
        .output()
        .unwrap();
    assert!(!suffix.status.success(), "no suffix branch");
    // dirty rides: modify, start another chunk, the edit is still there
    std::fs::write(d.join("a.txt"), "dirty").unwrap();
    let v = add(&d, "V");
    let (ok, _, err) = start(&d, &v, &[]);
    assert!(ok, "{err}");
    assert_eq!(
        std::fs::read_to_string(d.join("a.txt")).unwrap(),
        "dirty",
        "dirty carried"
    );
    assert_ne!(run_seat(&d, &v).0, "keep1");
}

/// A retry after a cut-then-refuse reuses the cut branch: no suffix pile-up,
// and a blocked chunk writes no run.
#[test]
fn a_retry_reuses_the_cut_branch_and_a_refusal_writes_no_run() {
    let (d, _) = repo();
    let a = add(&d, "A");
    let (ok, uid, err) = fael(
        &d,
        &["chunk", "add", "Blk", "--brief", "b", "--label", "blk"],
    );
    assert!(ok, "{err}");
    let b = uid.trim().to_string();
    let (ok, _, err) = fael(&d, &["chunk", "after", &b, &a, "needs a first"]);
    assert!(ok, "{err}");
    // blocked: cuts blk, then the gate refuses and the checkout is restored
    let (ok, _, err) = start(&d, &b, &[]);
    assert!(!ok, "blocked starts fail");
    assert!(err.contains("blocked") || err.contains("after"), "{err}");
    assert!(
        Command::new("git")
            .args(["rev-parse", "--verify", "refs/heads/blk"])
            .current_dir(&d)
            .output()
            .unwrap()
            .status
            .success(),
        "cut branch remains"
    );
    let (ok, show, err) = fael(&d, &["chunk", "show", &b, "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&show).unwrap();
    assert_eq!(v["state"], serde_json::json!("open"), "no run row");
    // forced retry: reuses blk instead of piling blk-2
    let (ok, _, err) = start(&d, &b, &["--force", "--because", "will rebase"]);
    assert!(ok, "{err}");
    assert_eq!(run_seat(&d, &b).0, "blk");
    assert!(
        !Command::new("git")
            .args(["rev-parse", "--verify", "refs/heads/blk-2"])
            .current_dir(&d)
            .output()
            .unwrap()
            .status
            .success(),
        "no suffix pile-up"
    );
}
