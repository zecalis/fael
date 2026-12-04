//! Hook budget with work.json present (contract 5a/5b): Stop and edit hooks do
//! one bounded file read — no git spawn, no sqlite open (no crew.db appears).

#![cfg(unix)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git(d: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(d)
        .stdout(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn shim(d: &Path) -> (PathBuf, String) {
    let dir = d.join(".shim");
    std::fs::create_dir_all(&dir).unwrap();
    let real = Command::new("which").arg("git").output().unwrap().stdout;
    let real = String::from_utf8(real).unwrap();
    let log = dir.join("spawned");
    let script = dir.join("git");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
            log.display(),
            real.trim()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    (log, path)
}

fn spawns(d: &Path, args: &[&str], stdin: &str) -> Vec<String> {
    let (log, path) = shim(d);
    let _ = std::fs::remove_file(&log);
    let tmp = d.join(".tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_fael"))
        .env("PATH", path)
        .env("FAEL_STATE_DIR", d.join(".state"))
        .env("HOME", d.join(".state").join("home"))
        .env("FAEL_NO_AUTO_UPDATE", "1")
        .env("TMPDIR", tmp)
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("FAEL_SESSION")
        .env_remove("CODEX_THREAD_ID")
        .args(args)
        .current_dir(d)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    assert!(c.wait().unwrap().success(), "fael {args:?}");
    let seen = std::fs::read_to_string(&log).unwrap_or_default();
    seen.lines().map(str::to_string).collect()
}

fn journal(d: &Path) -> PathBuf {
    let o = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .current_dir(d)
        .output()
        .unwrap();
    PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()).join("fael")
}

/// A repo with one live run in work.json and no crew.db anywhere.
fn repo() -> (PathBuf, PathBuf) {
    let d = std::env::temp_dir().join(format!("fael-workbudget-{}", fael_core::ulid()));
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("f1"), "x\n").unwrap();
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "init"]);
    // autosync's per-event `config fael.remote` probe is orthogonal pre-existing
    // behavior — switch it off so the count isolates the work.json path.
    std::fs::create_dir_all(d.join(".fael")).unwrap();
    std::fs::write(d.join(".fael/config.toml"), "[sync]\nauto = false\n").unwrap();
    let j = journal(&d);
    std::fs::create_dir_all(&j).unwrap();
    assert!(!j.join("crew.db").exists());
    std::fs::write(
        j.join("work.json"),
        format!(
            r#"{{"v":1,"runs":[{{"run":"R1","chunk":"01M00000000000000000000A1","title":"t","scope":["f1"],"branch":"main","base":"abc","worktree":"{}","session":"ses_b1","started":"2026-01-01T00:00:00Z"}}],"updated":""}}"#,
            d.display()
        ),
    )
    .unwrap();
    (d, j)
}

fn no_sqlite(j: &Path) {
    for f in [
        "crew.db",
        "crew.db-wal",
        "crew.db-shm",
        "fael.db",
        "work.json-wal",
    ] {
        assert!(!j.join(f).exists(), "{f} must not appear");
    }
}

/// Stop stamps telemetry through the file alone: no git, no sqlite.
#[test]
fn stop_with_work_json_spawns_no_git_and_opens_no_sqlite() {
    let (d, j) = repo();
    let seen = spawns(
        &d,
        &["hook", "stop"],
        &format!(
            r#"{{"cwd":"{}","session":"ses_b1","model":"opencode-go/m","cost":0.5,"client":"opencode"}}"#,
            d.display()
        ),
    );
    assert!(seen.is_empty(), "fael hook stop:\n{}", seen.join("\n"));
    no_sqlite(&j);
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(j.join("work.json")).unwrap()).unwrap();
    assert_eq!(v["runs"].as_array().unwrap().len(), 1);
    assert_eq!(v["runs"][0]["model"], "opencode-go/m");
    assert_eq!(v["runs"][0]["cost"], 0.5);
    assert_eq!(v["runs"][0]["client"], "opencode");
    assert!(v["runs"][0]["last_seen"].is_string());
}

/// Edit merges touched through the file alone: no git, no sqlite.
#[test]
fn edit_with_work_json_spawns_no_git_and_opens_no_sqlite() {
    let (d, j) = repo();
    let seen = spawns(
        &d,
        &["hook", "edit"],
        &format!(
            r#"{{"cwd":"{}","session":"ses_b1","files":["f1"]}}"#,
            d.display()
        ),
    );
    assert!(seen.is_empty(), "fael hook edit:\n{}", seen.join("\n"));
    no_sqlite(&j);
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(j.join("work.json")).unwrap()).unwrap();
    assert_eq!(v["runs"].as_array().unwrap().len(), 1);
    assert_eq!(v["runs"][0]["touched"], serde_json::json!(["f1"]));
}
