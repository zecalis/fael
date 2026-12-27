//! A `from: user` decision whose files all changed is still said at an edit of its file
//! (key product:row-lifecycle): once a session, one a push, at most five a session, and
//! never for an agent's own dormant decision.

use super::changed_hint::{add, edit_or_silent};
use super::{fael, repo};
use std::path::Path;

const SAID: &str = "the user decided this, its files changed since";

fn user_decision(d: &Path, text: &str, extra: &[&str]) -> String {
    let mut args = vec!["add", "decision", text, "--from", "user", "--force"];
    args.extend(extra);
    let (ok, out, err) = fael(d, &args, "");
    assert!(ok, "{err}");
    out.split_whitespace().next().unwrap().to_string()
}

fn write(d: &Path, file: &str, body: &str) {
    std::fs::write(d.join(file), body).unwrap();
}

#[test]
fn the_users_dormant_decision_is_said_once_and_the_agents_is_not() {
    let d = repo();
    write(&d, "src/a.rs", "// v1\n");
    user_decision(&d, "ship weekly", &["--files", "src/a.rs"]);
    add(&d, "decision", "agent picked a cache", "src/a.rs");
    write(&d, "src/a.rs", "// v2\n");
    let out = edit_or_silent(&d, "s1", "src/a.rs");
    assert!(out.contains(SAID) && out.contains("ship weekly"), "{out}");
    assert!(out.contains("ask the user before"), "{out}");
    assert!(!out.contains("agent picked a cache"), "{out}");
    assert!(!out.contains("fael bump"), "asks for no bump: {out}");
    let again = edit_or_silent(&d, "s1", "src/a.rs");
    assert!(!again.contains("ship weekly"), "{again}");
    let other = edit_or_silent(&d, "s2", "src/a.rs");
    assert!(other.contains("ship weekly"), "{other}");
}

#[test]
fn a_matching_file_a_neighbour_and_a_closed_call_stay_out() {
    let d = repo();
    write(&d, "src/a.rs", "// v1\n");
    write(&d, "src/b.rs", "// b\n");
    let id = user_decision(&d, "ship weekly", &["--files", "src/a.rs"]);
    let live = edit_or_silent(&d, "s1", "src/a.rs");
    assert!(
        live.contains("ship weekly") && !live.contains(SAID),
        "{live}"
    );
    write(&d, "src/a.rs", "// v2\n");
    let near = edit_or_silent(&d, "s2", "src/b.rs");
    assert!(!near.contains("ship weekly"), "{near}");
    let (ok, _, err) = fael(&d, &["close", &id, "user: done"], "");
    assert!(ok, "{err}");
    let gone = edit_or_silent(&d, "s3", "src/a.rs");
    assert!(!gone.contains("ship weekly"), "{gone}");
}

#[test]
fn one_a_push_newest_first_and_five_a_session() {
    let d = repo();
    write(&d, "src/a.rs", "// v1\n");
    for i in 0..7 {
        user_decision(&d, &format!("rule number {i}"), &["--files", "src/a.rs"]);
    }
    write(&d, "src/a.rs", "// v2\n");
    let said: Vec<String> = (0..7)
        .map(|_| edit_or_silent(&d, "s1", "src/a.rs"))
        .collect();
    for (i, out) in said.iter().enumerate() {
        let n = out.matches("rule number").count();
        assert_eq!(n, usize::from(i < 5), "push {i}: {out}");
    }
    assert!(said[0].contains("rule number 6"), "{}", said[0]);
    assert!(said[4].contains("rule number 2"), "{}", said[4]);
}

/// Stats tally it under its own name, and the next edit of the file earns it.
#[test]
fn stats_count_it_as_its_own_kind() {
    let d = repo();
    write(&d, "src/a.rs", "// v1\n");
    user_decision(&d, "ship weekly", &["--files", "src/a.rs"]);
    write(&d, "src/a.rs", "// v2\n");
    edit_or_silent(&d, "s1", "src/a.rs");
    let kind = || {
        let (ok, out, err) = fael(&d, &["stats", "--json", "--since", "all"], "");
        assert!(ok, "{err}");
        let v: serde_json::Value = serde_json::from_str(&out).expect(&out);
        let k = &v["said"]["ownercall"];
        (k["said"].as_u64(), k["earned"].as_u64())
    };
    assert_eq!(kind(), (Some(1), Some(0)));
    edit_or_silent(&d, "s1", "src/a.rs");
    assert_eq!(kind(), (Some(1), Some(1)));
}
