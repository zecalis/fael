//! A hand-off is state, not a claim: files changing after it (a commit) never
//! hide it (`dormant`), and session start hands over the first one whole.

use super::{fael, git, json, repo, state};
use std::path::Path;

fn add(d: &Path, kind: &str, text: &str, extra: &[&str]) -> String {
    let mut args = vec!["add", kind, text, "--files", "src/a.rs", "--force"];
    args.extend(extra);
    let (ok, out, err) = fael(d, &args, "");
    assert!(ok, "{err}");
    out.split_whitespace().next().unwrap().to_string()
}

/// Every stamped file changed: a decision and a plain note go dormant, a
/// hand-off of any kind stays.
#[test]
fn a_handoff_never_goes_dormant_from_file_changes() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// v1\n").unwrap();
    add(&d, "decision", "plain decision", &[]);
    add(&d, "note", "plain note", &[]);
    add(&d, "note", "handoff note", &["--key", "demo:handoff"]);
    add(&d, "todo", "handoff todo", &["--key", "other:handoff"]);
    add(
        &d,
        "decision",
        "handoff decision",
        &["--key", "third:handoff"],
    );
    std::fs::write(d.join("src/a.rs"), "// v2 changed\n").unwrap();
    let (ok, out, err) = fael(&d, &["find"], "");
    assert!(ok, "{err}");
    for gone in ["plain decision", "plain note"] {
        assert!(!out.contains(gone), "{gone} still live:\n{out}");
    }
    for kept in ["handoff note", "handoff todo", "handoff decision"] {
        assert!(out.contains(kept), "{kept} went dormant:\n{out}");
    }
}

/// What a session start put in front of the agent (empty when silent).
fn start(d: &Path, session: &str, source: &str) -> String {
    let input = format!(
        r#"{{"cwd":{},"session_id":"{session}","source":"{source}"}}"#,
        json(d)
    );
    let (ok, out, err) = fael(d, &["hook", "session-start", "--client", "claude"], &input);
    assert!(ok, "{err}");
    if out.is_empty() {
        return out;
    }
    let v: serde_json::Value = serde_json::from_str(&out).expect(&out);
    v.pointer("/hookSpecificOutput/additionalContext")
        .and_then(|c| c.as_str())
        .expect(&out)
        .to_string()
}

/// The ids the last session-start usage line says it handed over.
fn said_ids(d: &Path) -> Vec<String> {
    let usage = std::fs::read_to_string(state(d).join("usage.jsonl")).unwrap();
    let l = usage
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).expect(l))
        .rfind(|l| l["event"] == "session-start")
        .expect(&usage);
    l["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap().to_string())
        .collect()
}

fn handoff(d: &Path, key: &str, title: &str, body: &str) -> String {
    add(d, "note", body, &["--key", key, "--title", title])
}

const BODY: &str = "NEXT: wire the parser into the lexer. STATE: feat/x, committed, not pushed.";

/// Session start on the hand-off's branch: the first-ranked hand-off comes
/// whole, the second and a row `--to` the reader stay title lines, and the
/// `bodies:` footer is said once because titles remain.
#[test]
fn session_start_hands_over_the_first_handoff_whole() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    git(&d, &["switch", "-q", "-c", "feat/x"]);
    handoff(
        &d,
        "older:handoff",
        "older piece",
        "OLDER-BODY go on at step nine",
    );
    handoff(&d, "newer:handoff", "newer piece", BODY);
    add(
        &d,
        "issue",
        "ASSIGNED-BODY look at it",
        &["--title", "assigned row", "--to", "Hook-Test"],
    );
    let out = start(&d, "s1", "startup");
    assert!(out.contains(BODY), "first hand-off whole: {out}");
    assert!(out.contains("older piece"), "{out}");
    assert!(out.contains("assigned row"), "{out}");
    for body in ["OLDER-BODY", "ASSIGNED-BODY"] {
        assert!(!out.contains(body), "{body} given in full: {out}");
    }
    assert_eq!(out.matches("bodies: fael find").count(), 1, "{out}");
    assert!(out.find(BODY) < out.find("older piece"), "{out}");
    assert_eq!(said_ids(&d).len(), 3, "{out}");
}

/// Everything shown was given in full: no `bodies:` footer.
#[test]
fn a_lone_handoff_said_whole_has_no_bodies_footer() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    git(&d, &["switch", "-q", "-c", "feat/x"]);
    handoff(&d, "only:handoff", "only piece", BODY);
    let out = start(&d, "s1", "startup");
    assert!(out.contains(BODY), "{out}");
    assert!(!out.contains("bodies:"), "{out}");
    assert_eq!(said_ids(&d).len(), 1, "{out}");
    // a resume says nothing, a compact says it again — body and all
    assert!(start(&d, "s1", "resume").is_empty());
    assert!(start(&d, "s1", "compact").contains(BODY));
}

/// A body past the kickoff budget is never cut halfway: today's title-only
/// output, with the footer that says where the body is.
#[test]
fn a_body_over_the_budget_falls_back_to_titles() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    std::fs::write(
        d.join(".fael/config.toml"),
        "[budget]\nkickoff_tokens = 60\n",
    )
    .unwrap();
    git(&d, &["switch", "-q", "-c", "feat/x"]);
    let long = format!(
        "HEAD-OF-BODY {}",
        "and then more words follow here ".repeat(30)
    );
    handoff(&d, "big:handoff", "big piece", &long);
    let out = start(&d, "s1", "startup");
    assert!(out.contains("big piece"), "{out}");
    assert!(!out.contains("HEAD-OF-BODY"), "no body at all: {out}");
    assert_eq!(out.matches("bodies: fael find").count(), 1, "{out}");
}

/// A body line that itself starts `- [` is body, never a row: usage names
/// only the rows said, and the body arrives untouched.
#[test]
fn a_body_line_that_looks_like_a_row_is_not_counted() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    git(&d, &["switch", "-q", "-c", "feat/x"]);
    let id = handoff(
        &d,
        "tricky:handoff",
        "tricky piece",
        "NEXT: one\n- [01ZZZZZZZZ] issue fake row\n- [01YYYYYYYY] issue another\nLOOK: two",
    );
    let mine = add(
        &d,
        "issue",
        "second row",
        &["--title", "assigned row", "--to", "Hook-Test"],
    );
    let out = start(&d, "s1", "startup");
    assert!(out.contains("fake row"), "body arrives whole: {out}");
    assert_eq!(said_ids(&d), [id, mine], "{out}");
}

/// A hand-off filed on another branch, and a note `--to` the reader that is
/// no hand-off, never get a body.
#[test]
fn only_this_branchs_handoff_gets_a_body() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    git(&d, &["switch", "-q", "-c", "feat/y"]);
    handoff(
        &d,
        "other:handoff",
        "other branch piece",
        "OTHER-BODY elsewhere",
    );
    git(&d, &["switch", "-q", "-c", "feat/x"]);
    add(
        &d,
        "note",
        "ROUTED-BODY for you",
        &["--title", "routed note", "--to", "Hook-Test"],
    );
    let out = start(&d, "s1", "startup");
    assert!(out.contains("routed note"), "{out}");
    for body in ["OTHER-BODY", "ROUTED-BODY"] {
        assert!(!out.contains(body), "{body}: {out}");
    }
}

/// The body rides only when the whole brief still fits `kickoff_tokens`: a
/// second row that would push it over leaves the title-only brief, never a
/// body with the rest cut off.
#[test]
fn the_body_rides_only_inside_the_whole_budget() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    std::fs::write(
        d.join(".fael/config.toml"),
        "[budget]\nkickoff_tokens = 50\n",
    )
    .unwrap();
    git(&d, &["switch", "-q", "-c", "feat/x"]);
    handoff(
        &d,
        "older:handoff",
        "older piece",
        "OLDER-BODY go on at step nine",
    );
    handoff(&d, "newer:handoff", "newer piece", BODY);
    let out = start(&d, "s1", "startup");
    assert!(out.contains("newer piece"), "{out}");
    assert!(
        fael_core::est_tokens(&out) <= 50 || !out.contains(BODY),
        "body past the budget: {out}"
    );
}
