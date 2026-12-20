//! A `:handoff` key is a slot: saving again as a note or a todo replaces the
//! writer's one open note-or-todo on it, from the same branch. Another
//! writer's row, another branch's, several rows, a burst, an issue, a
//! different `--to` and any key that is no hand-off keep both.

use super::{fael, fael_env, mcp_add_env, names, repo};
use std::path::Path;

const PAST_BURST: &[(&str, &str)] = &[("FAEL_BURST_MS", "0")];

fn args<'a>(kind: &'a str, text: &'a str, key: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut a = vec!["add", kind, text, "--files", "src/a.rs", "--key", key];
    a.extend(extra);
    a
}

/// Add; returns (ok, stdout, stderr). `burst` files inside the same-burst window.
fn add(d: &Path, kind: &str, text: &str, key: &str, burst: bool) -> (bool, String, String) {
    let a = args(kind, text, key, &[]);
    if burst {
        fael(d, &a, "")
    } else {
        fael_env(d, &a, "", PAST_BURST)
    }
}

fn open(d: &Path) -> Vec<String> {
    let (ok, out, err) = fael(d, &["find", "--json"], "");
    assert!(ok, "{err}");
    out.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| v["id"].as_str().map(String::from))
        .collect()
}

fn id(out: &str) -> String {
    out.split_whitespace().next().unwrap().to_string()
}

fn git(d: &Path, args: &[&str]) {
    let st = std::process::Command::new("git")
        .args(args)
        .current_dir(d)
        .status()
        .unwrap();
    assert!(st.success(), "git {args:?}");
}

const K: &str = "demo:handoff";

#[test]
fn a_todo_replaces_my_open_note_on_the_handoff_key() {
    let d = repo();
    let (ok, out, err) = add(&d, "note", "first", K, false);
    assert!(ok, "{err}");
    let first = id(&out);
    let (ok, out, err) = add(&d, "todo", "second", K, false);
    assert!(ok, "{err}");
    assert!(names(&err, "superseded ", &first), "{err}");
    // the replaced row's kind, not the new one's
    assert!(err.contains("(open note, same key"), "{err}");
    assert!(
        err.contains("— was \"first\"; wrong one? fael restore "),
        "{err}"
    );
    assert_eq!(open(&d), [id(&out)]);
}

#[test]
fn a_note_replaces_my_open_todo_and_a_todo_replaces_a_todo() {
    let d = repo();
    let (_, out, _) = add(&d, "todo", "first", K, false);
    let (ok, out2, err) = add(&d, "note", "second", K, false);
    assert!(ok && names(&err, "superseded ", &id(&out)), "{err}");
    let (ok, out3, err) = add(&d, "todo", "third", K, false);
    assert!(ok && names(&err, "superseded ", &id(&out2)), "{err}");
    assert_eq!(open(&d), [id(&out3)]);
}

#[test]
fn another_branchs_handoff_is_kept_and_named() {
    let d = repo();
    let (_, first, _) = add(&d, "todo", "first", K, false);
    git(&d, &["switch", "-q", "-c", "feat/other"]);
    let (ok, second, err) = add(&d, "todo", "second", K, false);
    assert!(ok && !err.contains("superseded"), "{err}");
    assert!(
        err.contains("another branch") && err.contains("kept open"),
        "{err}"
    );
    assert_eq!(open(&d).len(), 2, "{first}{second}");
}

#[test]
fn another_writers_handoff_is_kept() {
    let d = repo();
    add(&d, "note", "mine", K, false);
    git(&d, &["config", "user.name", "Someone Else"]);
    let (ok, _, err) = add(&d, "todo", "theirs", K, false);
    assert!(ok && !err.contains("superseded"), "{err}");
    assert!(err.contains("another writer"), "{err}");
    assert_eq!(open(&d).len(), 2);
}

#[test]
fn a_burst_and_several_rows_keep_both() {
    let d = repo();
    add(&d, "note", "first", K, true);
    let (ok, _, err) = add(&d, "todo", "same burst", K, true);
    assert!(ok && err.contains("kept both"), "{err}");
    assert_eq!(open(&d).len(), 2);
    // now two open rows share the key: a third keeps all and says so
    let (ok, _, err) = add(&d, "todo", "third", K, false);
    assert!(ok && !err.contains("superseded"), "{err}");
    assert!(err.contains("kept all"), "{err}");
    assert_eq!(open(&d).len(), 3);
}

#[test]
fn an_issue_and_a_plain_key_behave_as_before() {
    let d = repo();
    // an issue on the hand-off key is another kind: neither side replaces
    add(&d, "issue", "a problem", K, false);
    let (_, _, err) = add(&d, "todo", "next", K, false);
    assert!(!err.contains("superseded"), "{err}");
    let (_, _, err) = add(&d, "issue", "another problem", K, false);
    assert!(!err.contains("superseded"), "{err}");
    assert_eq!(open(&d).len(), 3);
    // a key that is no hand-off: a todo never replaces a note
    let d = repo();
    add(&d, "note", "first", "auth:topic", false);
    let (_, _, err) = add(&d, "todo", "second", "auth:topic", false);
    assert!(!err.contains("superseded"), "{err}");
    assert_eq!(open(&d).len(), 2);
}

#[test]
fn a_row_for_someone_is_not_replaced_by_a_row_for_another_person() {
    let d = repo();
    let to = |who: &'static str, kind: &'static str, text: &'static str| {
        fael_env(&d, &args(kind, text, K, &["--to", who]), "", PAST_BURST)
    };
    let (_, first, _) = to("alice", "todo", "for alice");
    let (ok, _, err) = to("bob", "todo", "for bob");
    assert!(ok && !err.contains("superseded"), "{err}");
    assert!(err.contains("addressed to"), "{err}");
    assert_eq!(open(&d).len(), 2, "{first}");
    // the same addressee is a re-save
    let d = repo();
    let to = |who: &'static str, kind: &'static str, text: &'static str| {
        fael_env(&d, &args(kind, text, K, &["--to", who]), "", PAST_BURST)
    };
    let (_, first, _) = to("alice", "note", "for alice");
    let (ok, _, err) = to("alice", "todo", "still for alice");
    assert!(ok && names(&err, "superseded ", &id(&first)), "{err}");
    assert_eq!(open(&d).len(), 1);
    // my own re-save, to nobody, never takes the work alice was handed
    let (ok, _, err) = fael_env(&d, &args("todo", "mine now", K, &[]), "", PAST_BURST);
    assert!(ok && err.contains("addressed to alice"), "{err}");
    assert_eq!(open(&d).len(), 2);
}

#[test]
fn dry_run_and_mcp_say_the_same() {
    let d = repo();
    let (_, first, _) = add(&d, "note", "first", K, false);
    let mut a = args("todo", "second", K, &["--dry-run", "--json"]);
    a.push("--force");
    let (ok, out, err) = fael_env(&d, &a, "", PAST_BURST);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.lines().next().unwrap()).expect(&out);
    assert_eq!(v["verdict"], "KeyAct", "{out}");
    assert_eq!(v["target"], id(&first), "{out}");
    assert_eq!(open(&d).len(), 1, "dry run wrote nothing");
    let (is_err, text) = mcp_add_env(
        &d,
        serde_json::json!({"kind": "todo", "text": "second", "files": ["src/a.rs"],
            "key": K, "cwd": d}),
        PAST_BURST,
    );
    assert!(!is_err && text.contains("superseded"), "{text}");
    assert_eq!(open(&d).len(), 1);
}
