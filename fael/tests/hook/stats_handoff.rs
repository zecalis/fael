//! `fael stats` prints the after-handoff line from the run history (`runs.jsonl`) and usage lines.

use super::{fael_at, fael_env, json, repo, workctx};

#[test]
fn handoff_row_counts_once_under_writer_to_receiver_pair() {
    // a `:handoff` row written by a codex session and shown at a claude
    // session-start counts once under `codex→claude`
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    let (ok, _, err) = fael_env(&d, &["add", "note", "seed", "--files", "src/a.rs"], "", &[]);
    assert!(ok, "{err}");
    let codex_session = "thread-codex-1";
    let command = format!("*** Update File: {}", d.join("src/a.rs").display());
    let input = serde_json::json!({
        "cwd": d.to_string_lossy(),
        "session_id": codex_session,
        "tool_input": {"command": command},
    })
    .to_string();
    let (ok, _, err) = fael_env(&d, &["hook", "edit", "--client", "codex"], &input, &[]);
    assert!(ok, "{err}");
    let (ok, out, err) = fael_env(
        &d,
        &[
            "add",
            "note",
            "hand it over",
            "--files",
            "src/a.rs",
            "--key",
            "plan:x:handoff",
        ],
        "",
        &[("CODEX_THREAD_ID", codex_session)],
    );
    assert!(ok, "{err}");
    let id = out.split_whitespace().next().unwrap().to_string();
    let state = d.join("state");
    let repo_json = json(&d);
    let body = format!(
        "{{\"ts\":\"2026-09-26T00:00:00.000Z\",\"repo\":{repo_json},\"client\":\"codex\",\"event\":\"session-start\",\"bytes\":10,\"est_tokens\":3,\"ids\":[],\"session\":\"{codex_session}\"}}\n\
         {{\"ts\":\"2026-09-26T00:01:00.000Z\",\"repo\":{repo_json},\"client\":\"claude\",\"event\":\"session-start\",\"bytes\":10,\"est_tokens\":3,\"ids\":[\"{id}\"],\"session\":\"claude-sess-1\"}}\n"
    );
    std::fs::write(state.join("usage.jsonl"), body).unwrap();
    let (ok, out, err) = fael_at(&state, &d, &["stats", "--json"], "");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["value"]["handoffs_picked_up"], 1, "{out}");
    assert_eq!(v["value"]["handoffs_by_client"]["codex→claude"], 1, "{out}");
    assert_eq!(v["value"]["handoffs_same_client"], 0, "{out}");
    assert_eq!(v["value"]["handoffs_writer_unknown"], 0, "{out}");
    let (ok, out, err) = fael_at(&state, &d, &["stats", "--all"], "");
    assert!(ok, "{err}");
    assert!(
        out.contains("handoffs picked up ×1 — codex→claude 1"),
        "{out}"
    );
}

#[test]
fn stats_prints_the_after_handoff_line_from_run_history_and_usage() {
    // two closed runs: B started after A's hand-off (with), C has no `after` (without)
    let d = repo();
    let state = d.join("state");
    std::fs::create_dir_all(&state).unwrap();
    // crew writes after_handoff/done into the history line at run end (§5b)
    workctx::write_history(
        &d,
        vec![
            serde_json::json!({"v":1,"run":"R1","chunk":"B","session":"/p/sb.jsonl",
                "started":"2026-10-02T00:00:00Z","ended":"2026-10-02T02:00:00Z",
                "after_handoff":true,"done":true}),
            serde_json::json!({"v":1,"run":"R2","chunk":"C","session":"sc",
                "started":"2026-10-02T00:00:00Z","ended":"2026-10-02T02:00:00Z",
                "after_handoff":false,"done":false}),
        ],
    );
    let line = |ts: &str, s: &str, rest: &str| {
        format!(
            r#"{{"ts":"{ts}","repo":{},"client":"claude","session":"{s}",{rest}}}"#,
            json(&d)
        )
    };
    let body = [
        // one counted push opens the window (first usage per repo)
        line(
            "2026-10-01T12:00:00.000Z",
            "sa",
            r#""event":"read","bytes":10,"est_tokens":3,"ids":["A"]"#,
        ),
        line(
            "2026-10-02T00:10:00.000Z",
            "sb",
            r#""event":"find","found":["X"]"#,
        ),
        line(
            "2026-10-02T00:20:00.000Z",
            "sb",
            r#""event":"find","found":["X"]"#,
        ),
        line(
            "2026-10-02T00:30:00.000Z",
            "sc",
            r#""event":"call","cmd":"add","outcome":"reject","reason":"r""#,
        ),
    ]
    .join("\n");
    std::fs::write(state.join("usage.jsonl"), body + "\n").unwrap();
    let (ok, out, err) = fael_at(&state, &d, &["stats", "--all"], "");
    assert!(ok, "{err}");
    assert!(
        out.contains("  after-handoff runs: with 1 (done 1 · re-finds 1/2 finds · rejects 0) · without 1 (done 0 · re-finds 0/0 finds · rejects 1)"),
        "{out}"
    );
}
