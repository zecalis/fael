//! `fael hook` + `fael stats` against throwaway git repos. Each child gets its
//! own `FAEL_STATE_DIR` through `Command::env`, so the tests run in parallel.
//!
//! Thin entry only — the suites sit next to this file:
//! `autoupdate` (session-start's daily self-update check and its one Notice),
//! `stop` (turn end: bug lines stashed, never a block), `stop_lang` ([lang] marker/rows packs),
//! `session` (session-start + edit push), `clients` (codex/claude shapes), `opencode` (OpenCode V1/V2 shapes + neutral parity), `stats` (usage accounting),
//! `changed_hint` (PLAN-fael-file-hash chunk 2: the edit hint names changed rows),
//! `shadow` (PLAN-fael-file-hash chunk 3: an edit records no shadow),
//! `stats_golden` (PLAN-fael-sync chunk 2 golden pin),
//! `day` (PLAN-fael-sync chunk 3: `fael stats --day`),
//! `push_cap` (edit-push row cap + omitted line),
//! `push_once` (c3: push once per (session_id, row_id): repeat, restart,
//! cross-session, budget-cut keys),
//! `precision` (PLAN-fael-moat-token chunk 2: push footer + branch tag fixture),
//! `focus` (session Focus: focus.json written at start, read by the push),
//! `tied` (session start lists issues tied to the branch), `notify` (the
//! user channel: brief, reminder, receipt), `fix_net` (the fix-time net:
//! a fix phrase or a `fix:` commit with nothing filed).

mod adopted;
mod ask_sessions;
mod autosync;
mod autoupdate;
mod baseline;
mod carried;
mod changed_hint;
mod checkpoint;
mod client_rows;
mod clients;
mod close_hint;
mod compact;
mod contract_read;
mod day;
mod decision;
mod experience;
mod fix_net;
mod focus;
mod from_user;
mod handoff;
mod handoff_state;
mod held;
mod inbox;
mod liveness;
mod model;
mod notify;
mod opencode;
mod outcomes;
mod overlap;
mod owner_call;
mod precision;
mod prompt;
mod push_cap;
mod push_once;
mod replay;
mod review;
mod said;
mod seam;
mod search;
mod seen;
mod session;
mod shadow;
mod spent_notes;
mod stats;
mod stats_coherence;
mod stats_golden;
mod stats_handoff;
mod stats_models;
mod stats_sessions;
mod stop;
mod stop_lang;
mod stop_risk;
mod tags;
mod turn;
mod usage_month;
mod vault_session;
mod work_budget;
mod workctx;
mod worktree_push;
mod writer;
mod writer_dual;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn fael(dir: &Path, args: &[&str], stdin: &str) -> (bool, String, String) {
    fael_at(&state(dir), dir, args, stdin)
}

/// `fael` with extra env — for tests that file rows inside a hook session
/// (`CLAUDE_CODE_SESSION_ID`), which plain `fael` never sets.
fn fael_env(
    dir: &Path,
    args: &[&str],
    stdin: &str,
    envs: &[(&str, &str)],
) -> (bool, String, String) {
    fael_at_env(&state(dir), dir, args, stdin, envs)
}

/// `fael` with an explicit state dir — for tests that switch to a fresh one.
fn fael_at(state: &Path, dir: &Path, args: &[&str], stdin: &str) -> (bool, String, String) {
    fael_at_env(state, dir, args, stdin, &[])
}

/// `fael` with an explicit state dir AND extra env — for tests that need
/// both (e.g. a child `TMPDIR` to place the temp-dir boundary somewhere the
/// test controls).
fn fael_at_env(
    state: &Path,
    dir: &Path,
    args: &[&str],
    stdin: &str,
    envs: &[(&str, &str)],
) -> (bool, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_fael"));
    // a HOME with no client config: session-start's wiring check reads
    // nothing of this machine's ~/.claude
    c.args(args)
        .current_dir(dir)
        .env("FAEL_STATE_DIR", state)
        .env("HOME", state.join("home"))
        // session-start would start the daily self-update check (autoupdate.rs turns it on)
        .env("FAEL_NO_AUTO_UPDATE", "1");
    // hook-session ids never inherit from the test runner's own shell
    // (an OpenCode/Codex shell exports FAEL_SESSION/CODEX_THREAD_ID) —
    // tests that file inside a session say so in `envs`
    c.env_remove("FAEL_SESSION")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("FAEL_SESSION")
        .env_remove("CODEX_THREAD_ID")
        .env_remove("CODEX_THREAD_ID")
        .env_remove("FAEL_BURST_MS");
    for (k, v) in envs {
        c.env(k, v);
    }
    if !stdin.is_empty() {
        c.stdin(Stdio::piped());
    }
    let mut c = c
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !stdin.is_empty() {
        c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    }
    let o = c.wait_with_output().unwrap();
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (o.status.success(), s(&o.stdout), s(&o.stderr))
}

fn repo() -> PathBuf {
    let d = std::env::temp_dir().join(format!("fael-hook-{}", fael_core::ulid()));
    std::fs::create_dir_all(d.join("src")).unwrap();
    for args in [
        &["init", "-q"][..],
        &["config", "user.name", "Hook Test"],
        &["config", "user.email", "hook@example.com"],
    ] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(&d)
                .status()
                .unwrap()
                .success()
        );
    }
    Command::new("git")
        .args(["commit", "-q", "--allow-empty", "-m", "init"])
        .current_dir(&d)
        .status()
        .unwrap();
    std::fs::create_dir_all(d.join(".fael")).unwrap();
    d
}

/// True when the next push in `session` (JSON-encoded) carries the bug line
/// a stop stashed — the push takes it, so a second call is false.
fn flagged(d: &Path, session: &str) -> bool {
    let edit = format!(
        r#"{{"cwd":{},"session":{session},"files":["src/nothing.rs"]}}"#,
        json(d)
    );
    let (ok, out, _) = fael(d, &["hook", "edit"], &edit);
    assert!(ok, "{out}");
    out.contains("possible problem")
}

fn state(d: &Path) -> PathBuf {
    d.join("state")
}

fn git(d: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(args)
        .current_dir(d)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}");
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A sibling worktree of `d`'s clone (`<d>-wt`, branch `wt`): a note written
/// there is another worktree's word, said by the inbox line (01M88ZGB).
fn sibling(d: &Path) -> PathBuf {
    let wt = d.with_file_name(format!("{}-wt", d.file_name().unwrap().to_string_lossy()));
    git(
        d,
        &["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "wt"],
    );
    wt
}

fn commit(d: &Path, msg: &str) {
    std::fs::write(d.join("src/a.rs"), format!("// {msg}\n")).unwrap();
    assert!(
        Command::new("git")
            .args(["add", "-A"])
            .current_dir(d)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("git")
            .args(["commit", "-q", "-m", msg])
            .current_dir(d)
            .status()
            .unwrap()
            .success()
    );
}

/// A transcript file created strictly after the previous row and before the next commit, so the commit
/// is newer than the session start even at 1-second git granularity.
fn transcript(d: &Path, name: &str) -> PathBuf {
    // a row filed just before must land in an earlier ms than the birthtime,
    // or the hook (`>=` at ms precision) counts it as this session's row
    std::thread::sleep(std::time::Duration::from_millis(5));
    let p = d.join(name);
    std::fs::write(&p, "").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    p
}

fn json(v: &Path) -> String {
    serde_json::Value::String(v.to_string_lossy().into_owned()).to_string()
}

/// Drop the `fh` map from every log line whose text contains `needle`, so the
/// row reads as written before hashes existed (PLAN-fael-file-hash chunk 2:
/// stamped rows whose files still match earn no hint — the legacy hint only
/// runs for rows with no verdict).
fn strip_fh(d: &Path, needle: &str) {
    let log = d.join(".git/fael/log");
    let mut stack = vec![log];
    while let Some(p) = stack.pop() {
        for e in std::fs::read_dir(&p).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|x| x == "jsonl")
                && !path.to_string_lossy().ends_with(".close.jsonl")
            {
                let text = std::fs::read_to_string(&path).unwrap();
                let mut out = vec![];
                for line in text.lines() {
                    let mut v: serde_json::Value = serde_json::from_str(line).unwrap();
                    if v["text"].as_str().is_some_and(|t| t.contains(needle)) {
                        v.as_object_mut().unwrap().remove("fh");
                    }
                    out.push(serde_json::to_string(&v).unwrap());
                }
                std::fs::write(&path, out.join("\n") + "\n").unwrap();
            }
        }
    }
}
