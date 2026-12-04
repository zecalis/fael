//! Contract 5a/5b writer check: `chunk start` binds one live run in
//! `<journal>/work.json` matching `chunk status --json`; a Stop hook stamps its
//! telemetry; `chunk done` drops it and appends one `runs.jsonl` line.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn fael(dir: &Path, args: &[&str], stdin: &str) -> (bool, String, String) {
    let mut c = Command::new(crate::common::fael_bin())
        .args(args)
        .current_dir(dir)
        .env("FAEL_STATE_DIR", dir.join("state"))
        .env_remove("FAEL_DIR")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("FAEL_SESSION")
        .env_remove("CODEX_THREAD_ID")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (o.status.success(), s(&o.stdout), s(&o.stderr))
}

fn git(d: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(d)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}");
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn repo() -> (PathBuf, String) {
    let d = std::env::temp_dir().join(format!("fael-workfile-{}", fael_crew::ids::ulid()));
    std::fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(d.join("src/x.rs"), "one\n").unwrap();
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "init"]);
    let (ok, _, err) = fael(&d, &["plan", "new", "pl", "PL"], "");
    assert!(ok, "{err}");
    let (ok, out, err) = fael(
        &d,
        &[
            "chunk", "add", "wf work", "--plan", "pl", "--brief", "b", "--scope", "src/x.rs",
        ],
        "",
    );
    assert!(ok, "{err}");
    (d, out.trim().to_string())
}

fn journal(d: &Path) -> PathBuf {
    PathBuf::from(git(
        d,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    ))
    .join("fael")
}

fn work_runs(j: &Path) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(j.join("work.json")).expect("work.json");
    let v: serde_json::Value = serde_json::from_str(&text).expect("work.json parses");
    assert_eq!(v["v"], 1);
    v["runs"].as_array().expect("runs array").clone()
}

fn runs_lines(j: &Path) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(j.join("runs.jsonl")).expect("runs.jsonl");
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("history line parses"))
        .collect()
}

/// start binds one live run matching status --json; stop stamps telemetry;
// done drops it and appends exactly one history line.
#[test]
fn start_stop_done_round_trips_the_contract_files() {
    let (d, uid) = repo();
    let j = journal(&d);
    assert!(!j.join("work.json").exists(), "nothing writes before start");

    let (ok, _, err) = fael(&d, &["chunk", "start", &uid, "--session", "ses_wf1"], "");
    assert!(ok, "{err}");

    let side = {
        let (ok, out, err) = fael(&d, &["chunk", "status", &uid, "--json"], "");
        assert!(ok, "{err}");
        let v: serde_json::Value = serde_json::from_str(&out).expect("status --json");
        v.as_array()
            .unwrap()
            .iter()
            .find(|s| s["uid"] == uid.as_str())
            .expect("own side")
            .clone()
    };
    let runs = work_runs(&j);
    assert_eq!(runs.len(), 1, "exactly one live run");
    let live = &runs[0];
    for (k, v) in [
        ("run", &side["run"]),
        ("chunk", &side["uid"]),
        ("branch", &side["branch"]),
        ("base", &side["base"]),
        ("worktree", &side["worktree"]),
    ] {
        assert_eq!(&live[k], v, "work.json {k} matches status --json");
    }
    assert_eq!(live["session"], "ses_wf1");
    let run = live["run"].as_str().unwrap().to_string();

    let stop = serde_json::json!({
        "cwd": d.display().to_string(),
        "session": "ses_wf1",
        "model": "opencode-go/m",
        "cost": 1.25,
        "client": "opencode",
    })
    .to_string();
    let (ok, _, err) = fael(&d, &["hook", "stop"], &stop);
    assert!(ok, "{err}");
    let live = &work_runs(&j)[0];
    assert!(live["last_seen"].is_string(), "stop stamps last_seen");
    assert_eq!(live["model"], "opencode-go/m");
    assert_eq!(live["cost"], 1.25);
    assert_eq!(live["client"], "opencode");

    let (ok, _, err) = fael(
        &d,
        &["chunk", "done", &uid, "shipped x", "--left", "none"],
        "",
    );
    assert!(ok, "{err}");
    assert!(work_runs(&j).is_empty(), "done drops the live run");
    let lines = runs_lines(&j);
    assert_eq!(lines.len(), 1, "exactly one history line");
    let h = &lines[0];
    assert_eq!(h["v"], 1);
    assert_eq!(h["run"], run.as_str());
    assert_eq!(h["chunk"], uid.as_str());
    assert_eq!(h["session"], "ses_wf1");
    assert_eq!(h["done"], true, "the done event fell inside the run span");
    assert_eq!(h["after_handoff"], false);
    for k in ["started", "ended", "branch", "base"] {
        assert!(h[k].is_string(), "history carries {k}");
    }
    assert_eq!(h["model"], "opencode-go/m");
    assert_eq!(h["cost"], 1.25);
    assert_eq!(h["client"], "opencode");
    assert!(h["plan"].is_string(), "history names the plan");

    // the launcher reports the cost after the agent's done ended the run:
    // one more line for the row, the last one wins
    let (ok, _, err) = fael(&d, &["run", "end", &run, "--cost", "3.5"], "");
    assert!(ok, "{err}");
    let lines = runs_lines(&j);
    assert_eq!(lines.len(), 2, "re-appended once");
    assert_eq!(lines[1]["run"], run.as_str());
    assert_eq!(lines[1]["cost"], 3.5);
    assert!(j.join("chunks.json").exists(), "crew wrote the chunk index");
}
