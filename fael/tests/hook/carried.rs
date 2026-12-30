//! After a compaction the session is told again which open issues and todos it was
//! working with: the ones it opened by id, filed, or whose claim its branch holds.

use super::{fael, fael_env, json, repo};
use std::path::Path;

const S1: &[(&str, &str)] = &[("CLAUDE_CODE_SESSION_ID", "s1")];
const S2: &[(&str, &str)] = &[("CLAUDE_CODE_SESSION_ID", "s2")];
const HEAD: &str = "open work this session opened, filed or holds";

fn add(d: &Path, kind: &str, text: &str, who: &[(&str, &str)]) -> String {
    let key = text.replace(' ', "-");
    let args = ["add", kind, text, "--files", "src/a.rs", "--key", &key];
    let (ok, out, err) = fael_env(d, &args, "", who);
    assert!(ok, "{err}");
    out.split_whitespace().next().unwrap().to_string()
}

fn run(d: &Path, args: &[&str]) -> String {
    let (ok, out, err) = fael_env(d, args, "", S1);
    assert!(ok, "{args:?}: {err}");
    out
}

fn start(d: &Path, client: &str, source: &str) -> String {
    let input = format!(
        r#"{{"cwd":{},"session_id":"s1","source":"{source}"}}"#,
        json(d)
    );
    let (ok, out, err) = fael(d, &["hook", "session-start", "--client", client], &input);
    assert!(ok, "{err}");
    out
}

/// A repo the session `s1` of `client` already runs in: a row carries the session
/// that filed it only once a session start was seen.
fn begun(client: &str) -> std::path::PathBuf {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    start(&d, client, "startup");
    d
}

#[test]
fn a_compacted_session_gets_its_open_rows_back() {
    let d = begun("claude");
    let theirs = add(&d, "issue", "opened of another session", S2);
    let batch = add(&d, "todo", "opened in a batch", S2);
    let decided = add(&d, "decision", "opened but a decision", S2);
    let batch2 = add(&d, "issue", "opened beside it", S2);
    add(&d, "issue", "never looked at", S2);
    add(&d, "todo", "filed here", S1);
    add(&d, "note", "own note for the next session", S1);
    let done = add(&d, "issue", "filed and closed here", S1);
    run(
        &d,
        &[
            "close",
            &done,
            "missing guard → added it; guard `tests/a.rs`",
        ],
    );
    run(&d, &["find", &theirs]);
    run(&d, &["find", &decided]);
    run(&d, &["find", &batch, &batch2]);

    let out = start(&d, "claude", "compact");
    assert!(out.contains(HEAD), "{out}");
    for back in [
        "opened of another session",
        "opened in a batch",
        "opened beside it",
        "filed here",
    ] {
        assert!(out.contains(back), "{back} missing:\n{out}");
    }
    for not in [
        "never looked at",
        "own note",
        "filed and closed here",
        "opened but a decision",
    ] {
        assert!(!out.contains(not), "{not} listed:\n{out}");
    }
}

/// Only a compaction loses the context and goes on with the work: a new session has
/// nothing to get back, a resume still has it, a clear is the user starting over.
#[test]
fn only_a_compact_says_it() {
    let d = begun("claude");
    add(&d, "todo", "filed here", S1);
    for source in ["startup", "resume", "clear"] {
        let out = start(&d, "claude", source);
        assert!(!out.contains(HEAD), "{source}: {out}");
    }
    assert!(start(&d, "claude", "compact").contains(HEAD));
}

/// A session that touched no row stays silent.
#[test]
fn nothing_to_give_back_is_silent() {
    let d = begun("claude");
    add(&d, "issue", "of another session", S2);
    assert_eq!(start(&d, "claude", "compact"), "");
}

/// An opened row is given back at the next compaction only when it was opened again;
/// a row filed here stays this session's until it closes.
#[test]
fn an_opened_row_fades_and_an_own_row_stays() {
    let d = begun("claude");
    let theirs = add(&d, "issue", "opened once", S2);
    add(&d, "todo", "filed here", S1);
    run(&d, &["find", &theirs]);
    assert!(start(&d, "claude", "compact").contains("opened once"));
    let again = start(&d, "claude", "compact");
    assert!(again.contains("filed here"), "{again}");
    assert!(!again.contains("opened once"), "{again}");
}

#[test]
fn more_than_five_are_counted_with_ids_that_resolve() {
    let d = begun("claude");
    for n in 0..7 {
        add(&d, "todo", &format!("filed todo {n}"), S1);
    }
    let out = start(&d, "claude", "compact");
    assert_eq!(out.matches("- [").count(), 5, "{out:?}");
    let (_, call) = out.split_once("+2 more: fael ").expect(&out);
    let call = call.split("\\n").next().unwrap();
    let found = run(&d, &call.split(' ').collect::<Vec<_>>());
    assert!(
        found.contains("filed todo 0") && found.contains("filed todo 1"),
        "{found}"
    );
}

/// Codex sends the same event, with a thread id for a session.
#[test]
fn codex_gets_them_too() {
    let d = begun("codex");
    add(&d, "todo", "filed here", &[("CODEX_THREAD_ID", "s1")]);
    assert!(start(&d, "codex", "compact").contains("filed here"));
}

/// A claim is the branch's: the session on it gets the row back though it never
/// opened it by id.
#[test]
fn a_row_its_branch_holds_comes_back() {
    let d = begun("claude");
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(args)
            .current_dir(&d)
            .status()
            .unwrap();
        assert!(ok.success());
    };
    git(&["switch", "-q", "-c", "feat/held"]);
    let id = add(&d, "issue", "claimed on this branch", S2);
    add(&d, "issue", "free for anyone", S2);
    let (ok, _, err) = fael_env(&d, &["claim", &id], "", S2);
    assert!(ok, "{err}");
    let out = start(&d, "claude", "compact");
    assert!(out.contains("claimed on this branch"), "{out}");
    assert!(!out.contains("free for anyone"), "{out}");
}
