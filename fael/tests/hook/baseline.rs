//! A row is hidden from the edit push only when it was dormant before the session began
//! (issue 01MAV32N): the edit hook runs after the write, so an edit of a decision's only
//! file used to hide the decision from the very agent changing that file.

use super::changed_hint::{add, edit_or_silent};
use super::{fael, json, repo};
use std::path::Path;

fn start(d: &Path, session: &str, source: &str) {
    let input = format!(
        r#"{{"cwd":{},"session_id":"{session}","source":"{source}"}}"#,
        json(d)
    );
    let (ok, _, err) = fael(d, &["hook", "session-start", "--client", "claude"], &input);
    assert!(ok, "{err}");
}

fn write(d: &Path, body: &str) {
    std::fs::write(d.join("src/a.rs"), body).unwrap();
}

#[test]
fn the_sessions_own_edit_does_not_hide_a_one_file_decision() {
    let d = repo();
    write(&d, "// v1\n");
    add(&d, "decision", "retry uses backoff", "src/a.rs");
    start(&d, "s1", "startup");
    write(&d, "// v2\n");
    let out = edit_or_silent(&d, "s1", "src/a.rs");
    assert!(out.contains("retry uses backoff"), "{out}");
    write(&d, "// v3\n");
    let again = edit_or_silent(&d, "s1", "src/a.rs");
    assert!(!again.contains("retry uses backoff"), "said twice: {again}");
    // the next session starts on the changed file: dormant before it began
    start(&d, "s2", "startup");
    write(&d, "// v4\n");
    let next = edit_or_silent(&d, "s2", "src/a.rs");
    assert!(!next.contains("retry uses backoff"), "{next}");
}

/// A row filed after the start was not dormant then; a compact keeps the first start's set.
#[test]
fn a_row_filed_since_is_said_and_a_compact_keeps_the_set() {
    let d = repo();
    write(&d, "// v1\n");
    start(&d, "s1", "startup");
    add(&d, "decision", "filed by a peer", "src/a.rs");
    write(&d, "// v2\n");
    let out = edit_or_silent(&d, "s1", "src/a.rs");
    assert!(out.contains("filed by a peer"), "{out}");
    start(&d, "s1", "compact");
    write(&d, "// v3\n");
    let out = edit_or_silent(&d, "s1", "src/a.rs");
    assert!(out.contains("filed by a peer"), "told again: {out}");
}

/// The user's decision still awake at the start reads as a plain row, not "changed since".
#[test]
fn a_users_awake_decision_is_a_plain_row() {
    let d = repo();
    write(&d, "// v1\n");
    let args = ["add", "decision", "ship weekly", "--from", "user"];
    let (ok, _, err) = fael(&d, &[&args[..], &["--files", "src/a.rs"]].concat(), "");
    assert!(ok, "{err}");
    start(&d, "s1", "startup");
    write(&d, "// v2\n");
    let out = edit_or_silent(&d, "s1", "src/a.rs");
    assert!(out.contains("ship weekly"), "{out}");
    assert!(!out.contains("changed since"), "{out}");
    start(&d, "s2", "startup");
    let out = edit_or_silent(&d, "s2", "src/a.rs");
    assert!(out.contains("the user decided this"), "{out}");
}

/// A session an older fael started left an empty file: no set, so the disk alone decides.
#[test]
fn an_older_faels_empty_file_hides_as_before() {
    let d = repo();
    write(&d, "// v1\n");
    add(&d, "decision", "retry uses backoff", "src/a.rs");
    start(&d, "s1", "startup");
    let mut emptied = 0;
    for f in std::fs::read_dir(d.join("state/sessions")).unwrap() {
        let p = f.unwrap().path();
        if p.extension().is_some_and(|x| x == "started") {
            std::fs::write(p, "").unwrap();
            emptied += 1;
        }
    }
    assert_eq!(emptied, 1);
    write(&d, "// v2\n");
    let out = edit_or_silent(&d, "s1", "src/a.rs");
    assert!(!out.contains("retry uses backoff"), "{out}");
}
