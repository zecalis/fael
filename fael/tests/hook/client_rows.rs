//! Rows addressed to an agent client (`--to claude`) reach every session of it,
//! so a start lists only the newest few and counts the rest (01MB1V6A); a todo
//! nobody touched for days is counted, never listed.

use super::{fael, json, repo};
use std::path::Path;

/// A row filed `days` ago, written straight into the log so its time is fixed.
fn row(d: &Path, n: u8, kind: &str, to: &str, days: u64) {
    let ts = fael_core::rfc3339(fael_core::now_ms() - days * 86_400_000 - 1000 * u64::from(n));
    let line = format!(
        r#"{{"v":1,"id":"01K000000000000000000RXW{n:02}","ts":"{ts}","by":"fixture","kind":"{kind}","text":"row {n:02} of {kind}","files":["src/a.rs"],"to":"{to}"}}"#
    );
    let dir = d.join(".fael/log/fixture");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("2025-06.jsonl");
    let old = std::fs::read_to_string(&f).unwrap_or_default();
    std::fs::write(f, format!("{old}{line}\n")).unwrap();
}

fn start(d: &Path, source: &str) -> String {
    let input = format!(
        r#"{{"cwd":{},"session_id":"s1","source":"{source}"}}"#,
        json(d)
    );
    let (ok, out, err) = fael(d, &["hook", "session-start", "--client", "claude"], &input);
    assert!(ok, "{err}");
    out
}

#[test]
fn a_start_lists_the_newest_client_rows_and_counts_the_rest() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    // the note is the newest: it must not sit behind the older todos
    row(&d, 1, "note", "claude", 0);
    for n in 2..=5 {
        row(&d, n, "todo", "claude", 1);
    }
    for n in 6..=7 {
        row(&d, n, "todo", "claude", 9);
    }
    // addressed to the person: always listed, however old
    row(&d, 8, "todo", "hook-test", 9);
    let out = start(&d, "startup");
    for shown in ["row 01", "row 02", "row 03", "row 08"] {
        assert!(out.contains(shown), "{shown} missing:\n{out}");
    }
    for cut in ["row 04", "row 05", "row 06", "row 07"] {
        assert!(!out.contains(cut), "{cut} listed:\n{out}");
    }
    assert!(out.contains("untouched 9d"), "{out}");
    assert!(
        out.contains("+2 more to claude — fael find --kind todo"),
        "{out}"
    );
    assert!(out.contains("2 todos to claude untouched 5+ days"), "{out}");
    // the command it prints opens the oldest ones, by an id that resolves
    let (_, call) = out.split_once("bump: fael ").expect(&out);
    let call = call.split("\\n").next().unwrap();
    let (ok, found, err) = fael(&d, &call.split(' ').collect::<Vec<_>>(), "");
    assert!(
        ok && found.contains("row 06") && found.contains("row 07"),
        "{call}: {err}{found}"
    );
}

#[test]
fn a_start_with_only_untouched_todos_says_the_count_once() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    row(&d, 1, "todo", "claude", 9);
    let out = start(&d, "startup");
    assert!(out.contains("1 todo to claude untouched"), "{out}");
    assert!(!out.contains("row 01"), "{out}");
    assert!(start(&d, "resume").is_empty());
    assert!(start(&d, "compact").contains("1 todo to claude"));
}

#[test]
fn few_fresh_client_rows_need_no_count() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    row(&d, 1, "todo", "claude", 0);
    // another client's rows are not this one's to count
    row(&d, 2, "todo", "codex", 9);
    let out = start(&d, "startup");
    assert!(out.contains("row 01"), "{out}");
    assert!(
        !out.contains("more to") && !out.contains("untouched"),
        "{out}"
    );
}

/// Taking an untouched todo says to check it first, and the claim restarts its clock.
#[test]
fn next_warns_on_an_untouched_todo() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    super::git(&d, &["switch", "-q", "-c", "feat/x"]);
    row(&d, 1, "todo", "hook-test", 9);
    let (ok, out, err) = fael(&d, &["next"], "");
    assert!(ok && out.contains("row 01"), "{out}{err}");
    assert!(err.contains("was untouched for 9d"), "{err}");
    let (_, out, _) = fael(&d, &["find", "--kind", "todo"], "");
    assert!(!out.contains("untouched"), "{out}");
}

/// A hold whose branch is gone frees the todo in lists, so taking it warns too.
#[test]
fn a_dead_hold_does_not_hide_that_a_todo_was_untouched() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    super::git(&d, &["switch", "-q", "-c", "feat/x"]);
    row(&d, 1, "todo", "hook-test", 9);
    let f = d.join(".fael/log/fixture/2025-06.jsonl");
    let held = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, held.replace("}\n", ",\"held\":\"feat/gone\"}\n")).unwrap();
    let (ok, _, err) = fael(&d, &["next"], "");
    assert!(ok && err.contains("branch gone"), "{err}");
    assert!(err.contains("was untouched for 9d"), "{err}");
}
