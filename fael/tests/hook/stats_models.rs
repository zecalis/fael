//! Chunk stats-unknown + hint-split: `fael stats` splits the model read into
//! reported / hint-only / none.
//!
//! A fixture with one known and one unknown-model history run prints the
//! per-client real tokens, the per-model runs/cost, and one
//! `reported a · hint only b · none c` line — `--json` carries the same
//! numbers plus the unknown-% (hints count as unknown). A size hint
//! (`small`, `M`, `large`) counts under `hint only`, never under a model.
//! No runs (or no measured tokens) prints no line, so old output
//! is byte-identical (pinned in `stats_golden.rs`).

use super::{fael_at, json, repo, workctx};

/// One measured usage row plus one known and one unknown run row.
fn fixture() -> std::path::PathBuf {
    let d = repo();
    let state = d.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let usage = format!(
        r#"{{"ts":"2026-09-26T00:00:00.000Z","repo":{},"client":"claude","event":"read","bytes":10,"est_tokens":3,"ids":[],"real_tokens":{{"input_tokens":100,"cache_creation_input_tokens":20,"cache_read_input_tokens":30,"output_tokens":5}}}}"#,
        json(&d)
    );
    std::fs::write(state.join("usage.jsonl"), usage + "\n").unwrap();
    workctx::write_history(
        &d,
        vec![
            serde_json::json!({"v":1,"run":"R0","chunk":"U0","client":"claude","model":"opus","cost":2.17}),
            serde_json::json!({"v":1,"run":"R1","chunk":"U1","client":null,"model":null,"cost":null}),
        ],
    );
    d
}

/// One hint-model run row: a size word is never a reported model.
fn hint_fixture() -> std::path::PathBuf {
    let d = repo();
    let state = d.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let usage = format!(
        r#"{{"ts":"2026-09-26T00:00:00.000Z","repo":{},"client":"claude","event":"read","bytes":10,"est_tokens":3,"ids":[]}}"#,
        json(&d)
    );
    std::fs::write(state.join("usage.jsonl"), usage + "\n").unwrap();
    workctx::write_history(
        &d,
        vec![
            serde_json::json!({"v":1,"run":"R0","chunk":"U0","client":"claude","model":"opus","cost":2.17}),
            serde_json::json!({"v":1,"run":"R1","chunk":"U1","client":"claude","model":"small","cost":null}),
            serde_json::json!({"v":1,"run":"R2","chunk":"U2","client":"claude","model":"M","cost":null}),
            serde_json::json!({"v":1,"run":"R3","chunk":"U3","client":null,"model":"large","cost":null}),
            serde_json::json!({"v":1,"run":"R4","chunk":"U4","client":null,"model":null,"cost":null}),
        ],
    );
    d
}

#[test]
fn stats_names_unknown_model_and_cost() {
    let d = fixture();
    let state = d.join("state");
    let (ok, out, err) = fael_at(&state, &d, &["stats", "--all"], "");
    assert!(ok, "{err}");
    assert!(
        out.contains("  models: 2 runs · reported 1 · hint only 0 · none 1"),
        "{out}"
    );
    assert!(
        out.contains("  model claude/opus: 1 runs $2.170000 (unknown 0.0%)"),
        "{out}"
    );
    assert!(
        out.contains("  model unknown/unknown: 1 runs $0.000000 (unknown 100.0%)"),
        "{out}"
    );
    assert!(out.contains("  client claude: ×1 (~3 tokens)"), "{out}");
    let (ok, out, err) = fael_at(&state, &d, &["stats", "--json"], "");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v["models"],
        serde_json::json!({
            "total": 2, "with_client_model": 1, "hint_only": 0, "none": 1,
            "with_cost": 1,
            "unknown_model_pct": 50.0, "unknown_cost_pct": 50.0,
            "by_model": {
                "claude/opus": {"runs": 1, "cost": 2.17, "unknown_cost_pct": 0.0},
                "unknown/unknown": {"runs": 1, "cost": 0.0, "unknown_cost_pct": 100.0},
            },
        }),
        "{out}"
    );
    assert_eq!(
        v["context_by_client"],
        serde_json::json!({"claude": 150}),
        "{out}"
    );
}

#[test]
fn size_hint_counts_under_hint_only_not_a_model() {
    let d = hint_fixture();
    let state = d.join("state");
    let (ok, out, err) = fael_at(&state, &d, &["stats", "--all"], "");
    assert!(ok, "{err}");
    assert!(
        out.contains("  models: 5 runs · reported 1 · hint only 3 · none 1"),
        "{out}"
    );
    assert!(!out.contains("claude/small"), "{out}");
    assert!(!out.contains("/M:"), "{out}");
    assert!(!out.contains("/large:"), "{out}");
    let (ok, out, err) = fael_at(&state, &d, &["stats", "--json"], "");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["models"]["total"], serde_json::json!(5), "{out}");
    assert_eq!(
        v["models"]["with_client_model"],
        serde_json::json!(1),
        "{out}"
    );
    assert_eq!(v["models"]["hint_only"], serde_json::json!(3), "{out}");
    assert_eq!(v["models"]["none"], serde_json::json!(1), "{out}");
    assert_eq!(
        v["models"]["unknown_model_pct"],
        serde_json::json!(80.0),
        "{out}"
    );
}
