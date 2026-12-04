//! `find` and `chunk show` misses that are not misses (issue 01M4XKM4): words passed as separate
//! args are one text query, and an id with no row here names where it lives —
//! a chunk in this repo, or a row in another repo on this machine.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fael(dir: &Path, args: &[&str]) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_fael"))
        .args(args)
        .current_dir(dir)
        .env("FAEL_STATE_DIR", dir.join("state"))
        .output()
        .unwrap();
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (o.status.success(), s(&o.stdout), s(&o.stderr))
}

fn repo() -> PathBuf {
    let d = std::env::temp_dir().join(format!("fael-find-owner-{}", fael_core::ulid()));
    std::fs::create_dir_all(d.join("src")).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "Test User"],
        &["config", "user.email", "t@example.com"],
    ] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(&d)
                .status()
                .unwrap()
                .success()
        );
    }
    std::fs::create_dir_all(d.join(".fael")).unwrap();
    d.canonicalize().unwrap()
}

/// `add` a note on its own file; returns the new row's id.
fn add(d: &Path, text: &str) -> String {
    std::fs::write(d.join("src/a.rs"), "// x\n").unwrap();
    let (ok, out, err) = fael(d, &["add", "note", text, "--files", "src/a.rs"]);
    assert!(ok, "{err}");
    out.split_whitespace().next().unwrap().to_string()
}

/// `fael` with an explicit shared state dir (cross-repo tests without any
/// manual usage.jsonl: registration, not faked history, is what resolves).
fn fael_shared(dir: &Path, state: &Path, args: &[&str]) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_fael"))
        .args(args)
        .current_dir(dir)
        .env("FAEL_STATE_DIR", state)
        .output()
        .unwrap();
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (o.status.success(), s(&o.stdout), s(&o.stderr))
}

/// Register-on-write: with a fresh shared state dir (no usage, no registry),
/// an `add` in one repo registers it, so `find` from the other names it —
/// no usage.jsonl hand-written.
#[test]
fn an_add_in_another_repo_registers_it_without_usage() {
    let state = std::env::temp_dir().join(format!("fael-find-owner-reg-{}", fael_core::ulid()));
    let (here, there) = (repo(), repo());
    std::fs::write(there.join("src/a.rs"), "// x\n").unwrap();
    let (ok, out, err) = fael_shared(
        &there,
        &state,
        &[
            "add",
            "note",
            "a row of the other repo",
            "--files",
            "src/a.rs",
        ],
    );
    assert!(ok, "{err}");
    let id = out.split_whitespace().next().unwrap().to_string();
    // the write registered the repo (and nothing else needed faking)
    let reg = std::fs::read_to_string(state.join("repos")).unwrap_or_default();
    assert!(reg.contains(&there.display().to_string()), "{reg}");
    // drop the usage the add itself recorded: registration alone must resolve
    let _ = std::fs::remove_file(state.join("usage.jsonl"));
    let (ok, out, err) = fael_shared(&here, &state, &["find", &id]);
    assert!(!ok, "{out}");
    let all = format!("{out}{err}");
    let want = format!("{id} is a ledger note in {}", there.display());
    assert!(all.contains(&want), "{all}");
}

#[test]
fn words_as_separate_args_are_one_text_query() {
    let d = repo();
    let id = add(&d, "lead worker worktree layout");
    let (ok, out, err) = fael(&d, &["find", "lead", "worker", "worktree"]);
    assert!(ok, "{err}{out}");
    assert!(
        out.contains(&id[..8]) && !out.contains("not an id"),
        "{out}"
    );
}

/// One `chunks.json` entry, as crew writes the index (fael reads, never crew.db).
pub(crate) fn index_chunk(d: &std::path::Path, uid: &str, title: &str, brief: &str) {
    let cf = serde_json::json!({"v": 1, "chunks": [{"uid": uid, "seq": 1, "plan": "p",
        "plan_title": "P", "title": title, "brief": brief, "state": "open"}]});
    let dir = d.join(".git/fael");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("chunks.json"), cf.to_string()).unwrap();
}

#[test]
fn a_chunk_uid_shows_the_chunk() {
    let d = repo();
    let (ok, uid, err) = fael(&d, &["chunk", "add", "Post", "--brief", "Write it"]);
    assert!(ok, "{err}");
    let uid = uid.trim();
    // the index a workflow tool writes beside work.json (decision 01M913C2)
    index_chunk(&d, uid, "Post", "Write it");
    let row = add(&d, "a row beside the chunk");
    // alone, and in a batch beside a row: the brief prints, no reject
    for args in [vec!["find", uid], vec!["find", uid, &row]] {
        let (ok, out, err) = fael(&d, &args);
        assert!(ok, "{out}{err}");
        assert!(
            out.contains(&format!("# Post ({uid})")) && out.contains("Write it"),
            "{out}"
        );
    }
    // --json stays machine-shaped: the chunk is a reject, not markdown
    let (ok, out, err) = fael(&d, &["find", uid, "--json"]);
    assert!(
        !ok && format!("{out}{err}").contains("is a chunk here"),
        "{out}{err}"
    );
}

#[test]
fn an_id_from_another_repo_names_that_repo() {
    let (here, there) = (repo(), repo());
    add(&here, "a row of this repo");
    let id = add(&there, "a row of the other repo");
    // usage names the other repo, as any fael call in it would; outside an agent
    // session no call wrote usage yet, so the state dir may not exist
    std::fs::create_dir_all(here.join("state")).unwrap();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(here.join("state/usage.jsonl"))
        .unwrap();
    writeln!(f, "{}", serde_json::json!({"event": "call", "repo": there})).unwrap();
    let (ok, out, err) = fael(&here, &["find", &id]);
    assert!(!ok, "{out}");
    let all = format!("{out}{err}");
    let want = format!("{id} is a ledger note in {}", there.display());
    assert!(all.contains(&want), "{all}");
    // the MCP routing rides beside the CLI one, so an agent that cannot `cd`
    // (opencode, 2026-10-22) still knows where to point `cwd`
    let want_mcp = format!("(MCP: {{\"cwd\": \"{}\"}})", there.display());
    assert!(all.contains(&want_mcp), "{all}");
    // a token no repo owns stays a plain miss
    let (_, out, err) = fael(&here, &["find", "01M4ZZZZZZZZ"]);
    assert!(!format!("{out}{err}").contains(" is a "), "{out}{err}");
}

/// `close` for another repo's id names that repo (with the MCP routing, like
/// `find`): closing across repos is refused, never filed elsewhere.
#[test]
fn close_names_the_repo_that_owns_the_id() {
    let (here, there) = (repo(), repo());
    add(&here, "a row of this repo");
    let id = add(&there, "a row of the other repo");
    std::fs::create_dir_all(here.join("state")).unwrap();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(here.join("state/usage.jsonl"))
        .unwrap();
    writeln!(f, "{}", serde_json::json!({"event": "call", "repo": there})).unwrap();
    let (ok, out, err) = fael(&here, &["close", &id, "fixed elsewhere"]);
    assert!(!ok, "{out}");
    let all = format!("{out}{err}");
    assert!(all.contains("rejected: no row with id"), "{all}");
    let want = format!("{id} is a ledger note in {}", there.display());
    assert!(all.contains(&want), "{all}");
    let want_mcp = format!("(MCP: {{\"cwd\": \"{}\"}})", there.display());
    assert!(all.contains(&want_mcp), "{all}");
    // and nothing closed anywhere: the row is still open over there
    let (ok, out, err) = fael(&there, &["find", &id]);
    assert!(ok, "{out}{err}");
    assert!(!out.contains("closed:"), "{out}");
}

/// `chunk show` with another repo's uid names that repo (one lead tried four repos, 2026-10-14).
/// Registration, not faked history, is what resolves (crate-cut: crew never
/// reads usage history) — both repos share one state dir, and the `chunk add`
/// in the other repo registered it there.
#[test]
fn chunk_show_names_the_repo_that_owns_the_uid() {
    let (here, there) = (repo(), repo());
    let state = std::env::temp_dir().join(format!("fael-find-owner-{}", fael_core::ulid()));
    add(&here, "a row of this repo");
    let (ok, uid, err) = fael_shared(
        &there,
        &state,
        &["chunk", "add", "Post", "--brief", "Write it"],
    );
    assert!(ok, "{err}");
    let uid = uid.trim();
    let (ok, _, err) = fael_shared(&here, &state, &["chunk", "show", uid]);
    let want = format!(
        "rejected: chunk {uid} lives in {} — cd {} && fael chunk show {uid}",
        there.display(),
        there.display(),
    );
    assert!(!ok && err.contains(&want), "{err}");
}
