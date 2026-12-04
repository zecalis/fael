//! seam-switch: the edit-time lines read only the fael-owned work context —
//! `work.json` (live runs, drift, notes) and `chunks.json` (declared scopes) —
//! with no crew.db and no fael-crew. Each line keeps a fixture that it still
//! shows.

use super::{fael, json, repo, workctx};
use serde_json::json;
use std::path::Path;

fn edit(d: &Path, file: &str) -> String {
    std::fs::create_dir_all(d.join(file).parent().unwrap()).unwrap();
    std::fs::write(d.join(file), "// x\n").unwrap();
    let input = format!(
        r#"{{"cwd":{},"session_id":"s1","tool_input":{{"file_path":{}}}}}"#,
        json(Path::new(&workctx::wt(d))),
        json(&d.join(file))
    );
    let (ok, out, err) = fael(d, &["hook", "edit", "--client", "claude"], &input);
    assert!(ok, "{err}");
    out
}

fn chunk(uid: &str, label: &str, scope: &str, state: &str) -> serde_json::Value {
    json!({"uid": uid, "label": label, "plan": "p", "title": uid, "scope": [scope],
        "state": state})
}

#[test]
fn overlap_names_an_open_chunk_declared_in_the_index() {
    let d = repo();
    workctx::write_runs(&d, vec![workctx::run(&d, "U1", Some("s1"), json!({}))]);
    workctx::write_chunks(
        &d,
        vec![
            chunk("U1", "a", "src/a/", "running"),
            chunk("U2", "b", "src/b/", "open"),
        ],
    );
    let out = edit(&d, "src/b/x.rs");
    assert!(out.contains("src/b/x.rs — p/b (agent, open)"), "{out}");
    assert!(out.contains("fael chunk note U2"), "{out}");
    assert!(!edit(&d, "src/a/y.rs").contains("fael chunk note U2"));
}

#[test]
fn drift_and_inbox_lines_read_the_live_run() {
    let d = repo();
    let run = workctx::run(
        &d,
        "U1",
        Some("s1"),
        json!({"drift": {"event": "9", "fields": ["brief"]},
            "notes": [{"id": "4", "text": "rebase first", "session": "other",
                "worktree": "/elsewhere"}]}),
    );
    workctx::write_runs(&d, vec![run]);
    let out = edit(&d, "src/c.rs");
    assert!(
        out.contains("chunk U1 brief changed since you started (brief)"),
        "{out}"
    );
    assert!(out.contains("new note for chunk U1: rebase first"), "{out}");
}
