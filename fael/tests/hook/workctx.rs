//! Fixtures for the fael-owned work context (contract 5a/5b + decision
//! 01M913C2): tests seed `work.json`, `runs.jsonl` and `chunks.json` in the
//! clone journal the way a workflow tool writes them — never crew.db.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// `<repo>/.git/fael`: the journal a test repo's hooks read.
pub(crate) fn dir(d: &Path) -> PathBuf {
    let p = d.join(".git/fael");
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// The worktree string the hook resolves: `repo_at` canonicalizes, and the
/// temp dir lives under macOS's symlinked /var — store the real path.
pub(crate) fn wt(d: &Path) -> String {
    d.canonicalize()
        .unwrap_or_else(|_| d.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// One live run of this worktree bound to `session`; `extra` fields merge in.
pub(crate) fn run(d: &Path, chunk: &str, session: Option<&str>, extra: Value) -> Value {
    let mut r = json!({
        "run": format!("R-{chunk}"),
        "chunk": chunk,
        "title": format!("title {chunk}"),
        "worktree": wt(d),
        "session": session,
        "started": "2026-10-11T09:00:00Z",
    });
    if let (Some(m), Some(e)) = (r.as_object_mut(), extra.as_object()) {
        m.extend(e.clone());
    }
    r
}

pub(crate) fn write_runs(d: &Path, runs: Vec<Value>) {
    let wf = json!({"v": 1, "runs": runs, "updated": ""});
    std::fs::write(dir(d).join("work.json"), wf.to_string()).unwrap();
}

pub(crate) fn runs(d: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(dir(d).join("work.json")).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    v["runs"].as_array().cloned().unwrap_or_default()
}

/// One `runs.jsonl` line per value.
pub(crate) fn write_history(d: &Path, lines: Vec<Value>) {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(dir(d).join("runs.jsonl"), text).unwrap();
}

pub(crate) fn write_chunks(d: &Path, chunks: Vec<Value>) {
    let cf = json!({"v": 1, "chunks": chunks, "updated": ""});
    std::fs::write(dir(d).join("chunks.json"), cf.to_string()).unwrap();
}

/// A live run of chunk `uid` in this worktree, no session bound: what `chunk start` leaves.
pub(crate) fn hold(d: &Path, uid: &str) {
    write_runs(d, vec![run(d, uid, None, json!({}))]);
}

/// A note on chunk `uid`'s live run, written from `from`'s worktree by `session`: what
/// `chunk note` leaves in `work.json`. Ids count up from 1.
pub(crate) fn note(d: &Path, uid: &str, text: &str, session: Option<&str>, from: &Path) {
    let mut rs = runs(d);
    for r in rs.iter_mut().filter(|r| r["chunk"] == uid) {
        let notes = r["notes"].as_array().cloned().unwrap_or_default();
        let mut n =
            json!({"id": (notes.len() + 1).to_string(), "text": text, "worktree": wt(from)});
        if let Some(s) = session {
            n["session"] = json!(s);
        }
        let mut all = notes;
        all.push(n);
        r["notes"] = json!(all);
    }
    write_runs(d, rs);
}
