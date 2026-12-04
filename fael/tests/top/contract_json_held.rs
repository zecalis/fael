//! Contract 5c, continued: `held --json` input errors and `warnings[]` entries
//! (split from `contract_json.rs` for the file-size cap).

use crate::contract_json::{add_issue, fael, fael_out, repo};

/// 5c: a `--json` call that fails before any verdict is still one object on
/// stdout, with `error`, exit 2 — never mistaken for the gate's exit 1.
#[test]
fn held_json_input_error_is_an_envelope_with_exit_2() {
    let d = repo();
    for stdin in ["{ not json", "{\"since\": 7}", "{\"files\": \"src/a.rs\"}"] {
        for kind in ["start", "done"] {
            let o = fael_out(&d, &["held", kind, "--json"], stdin);
            assert_eq!(o.status.code(), Some(2), "{kind} {stdin}");
            assert!(o.stderr.is_empty(), "{kind} {stdin}");
            let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("one object");
            assert!(
                v["error"].as_str().is_some_and(|e| e.starts_with("held:")),
                "{v}"
            );
            assert_eq!(v["gate"]["refused"], false, "{v}");
        }
    }
    // an unknown kind fails the same way; a gate refusal stays exit 1, no `error`
    let o = fael_out(&d, &["held", "bogus", "--json"], "src/a.rs\n");
    assert_eq!(o.status.code(), Some(2));
    let linked = add_issue(&d, "src/a.rs", "linked bug for the exit-code split");
    let stdin = format!("src/a.rs\n---issues---\n{linked}\n");
    let o = fael_out(&d, &["held", "done", "--json"], &stdin);
    assert_eq!(o.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v.get("error").is_none(), "{v}");
}

/// 5c: `warnings[]` are whole entries the gate module built — never the header
/// line, a blank, or a re-split of prose — and the cap line is one entry.
#[test]
fn held_json_warnings_are_entries_not_prose_lines() {
    let d = repo();
    let ids: Vec<String> = (0..7)
        .map(|i| add_issue(&d, "src/a.rs", &format!("unlinked bug number {i}")))
        .collect();

    let (ok, out, err) = fael(&d, &["held", "start", "--json"], "src/a.rs\n");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    let w = v["warnings"].as_array().unwrap();
    assert_eq!(w.len(), 6, "five entries + one cap entry: {v}");
    assert!(
        w[..5].iter().all(|l| l.as_str().unwrap().starts_with("- ")),
        "{v}"
    );
    assert!(w[5].as_str().unwrap().starts_with("+2 more:"), "{v}");
    assert!(
        w.iter()
            .all(|l| !l.as_str().unwrap().contains("open issues on this scope")),
        "the header is prose, not a warning: {v}"
    );
    // the prose text still carries the header, byte-identical to the bare verb
    assert!(
        v["text"]
            .as_str()
            .unwrap()
            .contains("open issues on this scope"),
        "{v}"
    );

    let (ok, out, err) = fael(&d, &["held", "done", "--json"], "src/a.rs\n");
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    let w = v["warnings"].as_array().unwrap();
    assert_eq!(w.len(), 6, "{v}");
    assert!(
        w[..5]
            .iter()
            .all(|l| l.as_str().unwrap().starts_with("warn: open issue ")),
        "{v}"
    );
    assert!(w[5].as_str().unwrap().starts_with("+2 more:"), "{v}");

    // linking one drops it from the entries (and the count) on both verbs
    let stdin = format!("src/a.rs\n---issues---\n{}\n", ids[0]);
    let (ok, out, err) = fael(&d, &["held", "start", "--json"], &stdin);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(v["warnings"].as_array().unwrap().len(), 6, "{v}");
    assert!(
        v["warnings"][5].as_str().unwrap().starts_with("+1 more:"),
        "{v}"
    );
}
