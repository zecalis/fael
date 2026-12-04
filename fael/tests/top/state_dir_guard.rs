//! Every test file that spawns the fael binary points `FAEL_STATE_DIR` at a
//! scratch dir (directly or through a `state_env` helper), so a test run never
//! writes into the developer's real usage.jsonl (fael:01M4F3G0).

use std::path::{Path, PathBuf};

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn every_suite_spawning_fael_sets_a_state_dir() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for d in [root.join("tests"), root.join("../fael-core/tests")] {
        if d.is_dir() {
            rs_files(&d, &mut files);
        }
    }
    let me = file!().rsplit(['/', '\\']).next().unwrap();
    let leaks: Vec<_> = files
        .iter()
        .filter(|p| !p.ends_with(me))
        .filter(|p| {
            let s = std::fs::read_to_string(p).unwrap();
            (s.contains("CARGO_BIN_EXE_fael") || s.contains("fael_bin()"))
                && !s.contains("FAEL_STATE_DIR")
                && !s.contains("state_env(")
        })
        .collect();
    assert!(
        leaks.is_empty(),
        "spawns fael without FAEL_STATE_DIR: {leaks:?}"
    );
}

/// Contract 5d: crew never opens the ledger's files or fael's session/usage
/// state — it reads the ledger only through `fael find --json` (see
/// `fael-crew/src/repox.rs`). A direct open of a `.fael/log` row dir, a
/// usage/sessions/seen file, or a row `.jsonl` from crew source fails here.
/// Crew's own runtime state (registry `projects`, `held/`, drift cache) stays allowed.
#[test]
fn crew_never_opens_ledger_or_state_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rs_files(&root.join("../fael-crew/src"), &mut files);
    let mut leaks = Vec::new();
    for p in &files {
        // help prose describes fael's own commands (including its log layout);
        // the rule is about opens, not mentions.
        if p.components().any(|c| c.as_os_str() == "help") {
            continue;
        }
        let s = std::fs::read_to_string(p).unwrap();
        for (i, line) in s.lines().enumerate() {
            let t = line.trim();
            if t.starts_with("//") {
                continue;
            }
            let opens_log = line.contains(".fael/log")
                && (line.contains("read")
                    || line.contains("open")
                    || line.contains("join")
                    || line.contains("walk")
                    || line.contains("exists")
                    || line.contains("metadata")
                    || line.contains("File"));
            if opens_log
                || line.contains("usage.jsonl")
                || line.contains("find-misses.jsonl")
                || line.contains("\".seen\"")
                || line.contains("\".tally\"")
                || line.contains(".join(\"log\")")
            {
                leaks.push(format!("{}:{}: {t}", p.display(), i + 1));
            }
        }
    }
    assert!(
        leaks.is_empty(),
        "crew opens ledger/state files: {leaks:#?}"
    );
}
