//! f4 liveness: every edit and every session-start stamps the live run's
//! `last_seen`, not Stop only — a live turn longer than 30 min without Stop
//! must not read stalled.

use super::{fael, json, repo, workctx};
use serde_json::json;
use std::path::Path;

fn wt(d: &Path) -> String {
    workctx::wt(d)
}

/// One unstamped live run of this worktree in `work.json`.
fn live_run(d: &Path, session: &str) {
    workctx::write_runs(d, vec![workctx::run(d, "U1", Some(session), json!({}))]);
}

fn last_seen(d: &Path) -> Option<String> {
    workctx::runs(d)[0]["last_seen"].as_str().map(String::from)
}

#[test]
fn claude_edit_stamps_the_live_run() {
    let d = repo();
    live_run(&d, "s1");
    assert_eq!(last_seen(&d), None);
    let input = format!(
        r#"{{"cwd":{},"session_id":"s1","tool_input":{{"file_path":"src/a.rs"}}}}"#,
        json(Path::new(&wt(&d))),
    );
    let (ok, _, err) = fael(&d, &["hook", "edit", "--client", "claude"], &input);
    assert!(ok, "{err}");
    assert!(last_seen(&d).is_some(), "edit stamps liveness");
}

#[test]
fn opencode_edit_stamps_the_live_run() {
    let d = repo();
    live_run(&d, "s1");
    assert_eq!(last_seen(&d), None);
    // the plugin speaks neutral: the client rides in the body, no --client flag
    let input = format!(
        r#"{{"cwd":{},"client":"opencode","session":"s1","files":["src/a.rs"]}}"#,
        json(Path::new(&wt(&d))),
    );
    let (ok, _, err) = fael(&d, &["hook", "edit"], &input);
    assert!(ok, "{err}");
    assert!(last_seen(&d).is_some(), "edit stamps liveness");
}

#[test]
fn session_start_stamps_the_live_run() {
    let d = repo();
    live_run(&d, "s1");
    assert_eq!(last_seen(&d), None);
    let input = format!(
        r#"{{"cwd":{},"session_id":"s1"}}"#,
        json(Path::new(&wt(&d)))
    );
    let (ok, _, err) = fael(&d, &["hook", "session-start", "--client", "claude"], &input);
    assert!(ok, "{err}");
    assert!(last_seen(&d).is_some(), "session-start stamps liveness");
}
