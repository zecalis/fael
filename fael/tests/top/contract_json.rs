//! Contract 5c, 5d, 5h (crew-v2 seam-json): the JSON fael-crew reads.
//! `held --json` is one envelope with a separate gate verdict, `find --json`
//! rows carry `state` + `closed_why` from the same decision the lists use,
//! and `version --json` names the contract versions. Human output stays
//! byte-identical: the JSON `text` equals what the bare verb prints.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Per-child `FAEL_STATE_DIR` under the repo, so a real session on this
/// machine never leaks in (same shape as `cli.rs`).
fn state_env(c: &mut Command, dir: &Path) {
    let root = dir.ancestors().find(|p| p.join(".git").exists()).unwrap();
    c.env("FAEL_STATE_DIR", root.join("state"));
}

pub(crate) fn fael_out(dir: &Path, args: &[&str], stdin: &str) -> std::process::Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_fael"));
    c.args(args).current_dir(dir);
    state_env(&mut c, dir);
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
    c.wait_with_output().unwrap()
}

pub(crate) fn fael(dir: &Path, args: &[&str], stdin: &str) -> (bool, String, String) {
    let o = fael_out(dir, args, stdin);
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (o.status.success(), s(&o.stdout), s(&o.stderr))
}

fn git(d: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .args(args)
            .current_dir(d)
            .status()
            .unwrap()
            .success(),
        "git {args:?}"
    );
}

pub(crate) fn repo() -> PathBuf {
    let d = std::env::temp_dir().join(format!("fael-contract-json-{}", fael_core::ulid()));
    std::fs::create_dir_all(d.join("src")).unwrap();
    for args in [
        &["init", "-q"][..],
        &["config", "user.name", "Contract Test"],
        &["config", "user.email", "contract@example.com"],
    ] {
        git(&d, args);
    }
    std::fs::write(d.join("src/a.rs"), "// x\n").unwrap();
    std::fs::create_dir_all(d.join(".fael")).unwrap();
    d
}

/// `add` an issue on its own file; returns the new row's id (stdout's first token).
pub(crate) fn add_issue(d: &Path, file: &str, text: &str) -> String {
    let (ok, out, err) = fael(d, &["add", "issue", text, "--files", file], "");
    assert!(ok, "{err}");
    out.split_whitespace().next().unwrap().to_string()
}

/// 5c: `held done --json` with a linked open issue refuses with the gate —
/// one JSON object, exit 1. Once closed, the same call passes, exit 0.
#[test]
fn held_done_json_gate_refuses_then_passes() {
    let d = repo();
    let linked = add_issue(&d, "src/a.rs", "linked bug stays open");
    let stdin = format!("src/a.rs\n---issues---\n{linked}\n");

    let (ok, out, err) = fael(&d, &["held", "done", "--json"], &stdin);
    assert!(!ok, "gate refusal keeps exit 1: {out}{err}");
    assert!(
        err.is_empty(),
        "stdout carries the verdict, not stderr: {err}"
    );
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert_eq!(v["v"], 1, "{v}");
    assert!(v.get("text").and_then(|t| t.as_str()).is_some(), "{v}");
    assert_eq!(v["warnings"], serde_json::json!([]), "{v}");
    assert_eq!(v["gate"]["refused"], true, "{v}");
    assert_eq!(v["gate"]["unclosed"], serde_json::json!([linked]), "{v}");

    let (ok, _, err) = fael(
        &d,
        &[
            "close",
            &linked,
            "stale cache -> invalidate on mtime; guard `src/a.rs`",
        ],
        "",
    );
    assert!(ok, "{err}");
    let (ok, out, err) = fael(&d, &["held", "done", "--json"], &stdin);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert_eq!(v["gate"]["refused"], false, "{v}");
    assert_eq!(v["gate"]["unclosed"], serde_json::json!([]), "{v}");

    // the JSON text is the human text, byte for byte — prose never changes
    let (ok, human, err) = fael(&d, &["held", "done"], &stdin);
    assert!(ok, "{err}");
    assert_eq!(v["text"], serde_json::json!(human), "human output moved");
}

/// 5c: stdin also takes one JSON object beside the marker lines.
#[test]
fn held_done_json_stdin_json_object() {
    let d = repo();
    let linked = add_issue(&d, "src/a.rs", "linked bug via json stdin");
    let stdin = serde_json::json!({
        "files": ["src/a.rs"],
        "linked": [linked],
        "since": "2026-01-01T00:00:00.000Z",
    })
    .to_string();
    let (ok, out, err) = fael(&d, &["held", "done", "--json"], &stdin);
    assert!(!ok, "{out}{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert_eq!(v["gate"]["refused"], true, "{v}");

    // a present-but-wrong-typed field rejects fail-closed — dropping `linked`
    // would pass the gate with an open linked issue still out
    let bad = format!("{{\"files\":[\"src/a.rs\"],\"linked\":{linked:?}}}");
    let o = fael_out(&d, &["held", "done", "--json"], &bad);
    assert_eq!(o.status.code(), Some(2), "wrong-typed linked must reject");
    assert!(o.stderr.is_empty(), "the verdict rides stdout");
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("one JSON object");
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("must be an array of strings"),
        "{v}"
    );
}

/// 5c: `held start --json` is the same envelope and never a gate — nothing
/// refuses a start, linked issues or not.
#[test]
fn held_start_json_is_never_a_gate() {
    let d = repo();
    let linked = add_issue(&d, "src/a.rs", "linked bug on the start path");
    let stdin = format!("src/a.rs\n---issues---\n{linked}\n");
    let (ok, out, err) = fael(&d, &["held", "start", "--json"], &stdin);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert_eq!(v["v"], 1, "{v}");
    assert_eq!(v["gate"]["refused"], false, "{v}");
    assert_eq!(v["gate"]["unclosed"], serde_json::json!([]), "{v}");

    let (ok, human, err) = fael(&d, &["held", "start"], &stdin);
    assert!(ok, "{err}");
    assert_eq!(v["text"], serde_json::json!(human), "human output moved");
}

/// 5d: `find --json` rows carry the list's own verdict — `state` plus the
/// `closed:` note `--full` shows — beside every field the row already had.
#[test]
fn find_json_rows_carry_list_state() {
    let d = repo();
    let open = add_issue(&d, "src/a.rs", "open bug keeps state");
    let shut = add_issue(&d, "src/a.rs", "shut bug reads closed");
    let (ok, _, err) = fael(
        &d,
        &[
            "close",
            &shut,
            "stale cache -> invalidate on mtime; guard `src/a.rs`",
        ],
        "",
    );
    assert!(ok, "{err}");

    let (ok, out, err) = fael(&d, &["find", &shut, "--all", "--json"], "");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert_eq!(v["id"], serde_json::json!(shut), "{v}");
    assert_eq!(v["state"], serde_json::json!("closed"), "{v}");
    let why = v["closed_why"].as_str().expect("closed_why rides along");
    assert!(why.contains("invalidate on mtime"), "{v}");

    let (ok, out, err) = fael(&d, &["find", &open, "--json"], "");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert_eq!(v["state"], serde_json::json!("open"), "{v}");
    assert!(v["closed_why"].is_null(), "open rows carry null: {v}");

    // a superseded row names its successor's verdict, not the close text
    let (ok, out, err) = fael(
        &d,
        &[
            "add",
            "note",
            "newer note wins",
            "--files",
            "src/a.rs",
            "--supersedes",
            &open,
        ],
        "",
    );
    assert!(ok, "{err}");
    let newer = out.split_whitespace().next().unwrap().to_string();
    let (ok, out, err) = fael(&d, &["find", &open, "--all", "--json"], "");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert_eq!(v["state"], serde_json::json!("superseded"), "{v}");

    // superseded wins over closed too — the row replaced after closing still
    // reads its successor's verdict, as the lists show it
    let (ok, _, err) = fael(
        &d,
        &[
            "add",
            "note",
            "newer still",
            "--files",
            "src/a.rs",
            "--supersedes",
            &shut,
        ],
        "",
    );
    assert!(ok, "{err}");
    let (ok, out, err) = fael(&d, &["find", &shut, "--all", "--json"], "");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert_eq!(v["state"], serde_json::json!("superseded"), "{v}");

    // dormant: every stamped file changed since, so the live row hides — with
    // --all it reads dormant, never open, and closed_why stays null
    std::fs::write(d.join("src/a.rs"), "// changed\n").unwrap();
    let (ok, out, err) = fael(&d, &["find", &newer, "--all", "--json"], "");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert_eq!(v["state"], serde_json::json!("dormant"), "{v}");
    assert!(v["closed_why"].is_null(), "dormant rows carry null: {v}");
}

/// 5h: hidden `version --json` names the contract versions; human prose stays.
#[test]
fn version_json_names_contracts() {
    let d = repo();
    let (ok, out, err) = fael(&d, &["version", "--json"], "");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("one JSON object");
    assert!(v["fael"].as_str().is_some_and(|s| !s.is_empty()), "{v}");
    assert_eq!(
        v["contracts"],
        serde_json::json!({"work": 1, "runs": 1, "ledger": 1, "held": 1}),
        "{v}"
    );

    let (ok, human, _) = fael(&d, &["--version"], "");
    assert!(ok && human.starts_with("fael "), "{human}");
}

/// 5d: several ids in one call ride the `many` path — every row carries state.
#[test]
fn find_json_many_ids_each_row_carries_state() {
    let d = repo();
    let open = add_issue(&d, "src/a.rs", "many path open bug");
    let shut = add_issue(&d, "src/a.rs", "many path shut bug");
    let (ok, _, err) = fael(
        &d,
        &[
            "close",
            &shut,
            "stale cache -> invalidate on mtime; guard `src/a.rs`",
        ],
        "",
    );
    assert!(ok, "{err}");
    let (ok, out, err) = fael(&d, &["find", &open, &shut, "--all", "--json"], "");
    assert!(ok, "{err}");
    let rows: Vec<serde_json::Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows.len(), 2, "{out}");
    for r in &rows {
        let want = if r["id"] == serde_json::json!(open) {
            "open"
        } else {
            "closed"
        };
        assert_eq!(r["state"], serde_json::json!(want), "{r}");
        assert_eq!(r["closed_why"].is_null(), want == "open", "{r}");
    }
}

/// 5h: the floor check runs from anywhere — outside a git repo too — and an
/// extra argument is refused, not swallowed.
#[test]
fn version_json_works_outside_a_repo_and_refuses_extras() {
    let d = std::env::temp_dir().join(format!("fael-contract-json-norepo-{}", fael_core::ulid()));
    std::fs::create_dir_all(&d).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_fael"))
        .args(["version", "--json"])
        .current_dir(&d)
        .env("FAEL_STATE_DIR", d.join("state"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("one JSON object");
    assert_eq!(v["contracts"]["ledger"], 1, "{v}");

    let o = Command::new(env!("CARGO_BIN_EXE_fael"))
        .args(["version", "bogus"])
        .current_dir(&d)
        .env("FAEL_STATE_DIR", d.join("state"))
        .output()
        .unwrap();
    assert!(!o.status.success(), "version <arg> must not pass silently");
}
