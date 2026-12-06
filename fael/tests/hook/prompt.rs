//! UserPromptSubmit says nothing: the key pointer it used to say earned 22%
//! and was cut (decision 01M5528X). The one line it says: a prompt that is a
//! `chunk <verb> …` command, handed back as `fael chunk …` when fael-crew is installed.

use super::{fael, json, repo};

#[test]
fn a_prompt_naming_an_open_key_says_nothing() {
    let d = repo();
    std::fs::write(d.join("src/a.rs"), "// a\n").unwrap();
    let add = [
        "add",
        "decision",
        "append-only",
        "--files",
        "src/a.rs",
        "--key",
        "vela:credit-ledger",
    ];
    let (ok, _, err) = fael(&d, &add, "");
    assert!(ok, "{err}");
    let input = format!(
        r#"{{"cwd":{},"session_id":"s1","prompt":"vela:credit-ledger — is there credit ledger code yet?"}}"#,
        json(&d)
    );
    let (ok, out, _) = fael(&d, &["hook", "prompt", "--client", "claude"], &input);
    assert!(ok && out.is_empty(), "{out}");
}

/// 01M3XKB7H: a changed UserPromptSubmit payload must not switch the hint off
/// silently — the parse failure goes to stderr, the reply still fails open.
#[test]
fn prompt_hook_cries_about_an_unparsable_payload() {
    let d = repo();
    let (ok, out, err) = fael(&d, &["hook", "prompt", "--client", "claude"], "{oops");
    assert!(
        ok && out.is_empty() && err.contains("unparsable"),
        "{out} {err}"
    );
}

/// 01M3XKB7H: serde defaults every field, so a renamed `prompt` parses Ok with
/// empty text — that shape change is logged too, not swallowed.
#[test]
fn prompt_hook_cries_about_a_missing_prompt_field() {
    let d = repo();
    let input = format!(
        r#"{{"cwd":{},"session_id":"s1","prompt_text":"credit"}}"#,
        json(&d)
    );
    let (ok, out, err) = fael(&d, &["hook", "prompt", "--client", "claude"], &input);
    assert!(
        ok && out.is_empty() && err.contains("no `prompt` text"),
        "{out} {err}"
    );
}

// Captured via the CLI /hooks trust UI on 2026-10-31.
// CLI 0.166.0-alpha.5.1, bundled in Desktop 26.1027.30824.
// Paths, identifiers and prompt redacted. This proves payload compatibility,
// not complete Desktop/CLI lifecycle parity.
#[test]
fn codex_prompts_remain_silent_across_turns() {
    let d = repo();
    for turn in ["turn-1", "turn-2"] {
        let mut payload: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/codex-prompt.json")).unwrap();
        payload["cwd"] = serde_json::json!(d);
        payload["turn_id"] = serde_json::json!(turn);
        let input = payload.to_string();
        let (ok, out, err) = fael(&d, &["hook", "prompt", "--client", "codex"], &input);
        assert!(ok && out.is_empty() && err.is_empty(), "{out} {err}");
    }
}

/// `fael` copied beside an optional fake `fael-crew`, PATH holding only git: `locate` finds
/// crew only when the test puts it there (the build dir may hold a real one).
#[cfg(unix)]
fn prompt_with_crew(crew: bool, prompt: &str) -> (String, String) {
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};
    let d = repo();
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_fael"), bin.join("fael")).unwrap();
    if crew {
        std::fs::write(bin.join("fael-crew"), "#!/bin/sh\necho fael-crew 9.9.9\n").unwrap();
        std::fs::set_permissions(
            bin.join("fael-crew"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let path = d.join("path");
    std::fs::create_dir_all(&path).unwrap();
    let git = Command::new("which").arg("git").output().unwrap().stdout;
    let _ = std::os::unix::fs::symlink(String::from_utf8(git).unwrap().trim(), path.join("git"));
    let input = serde_json::json!({"cwd": d, "session_id": "s1", "prompt": prompt}).to_string();
    let mut c = Command::new(bin.join("fael"))
        .args(["hook", "prompt", "--client", "claude"])
        .current_dir(&d)
        .env("PATH", &path)
        .env("FAEL_STATE_DIR", d.join("state"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    assert!(o.status.success());
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (s(&o.stdout), s(&o.stderr))
}

/// An opencode agent given `chunk start <uid>` ran `fael claim <uid>` twice before it found
/// the verb (2026-12-06): with fael-crew installed the prompt hook hands the command back as
/// the `fael chunk` call to run; without it, or for prose, it stays silent.
#[cfg(unix)]
#[test]
fn a_chunk_command_prompt_is_handed_back_only_with_crew() {
    let uid = "01M94DR6WFV4X8ZA3H0GJEQ7J2";
    let (out, err) = prompt_with_crew(true, &format!("chunk start {uid}"));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out} {err}"));
    let ctx = v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or_default();
    assert!(
        ctx.contains(&format!("run it: `fael chunk start {uid}`")),
        "{out}"
    );
    let (out, err) = prompt_with_crew(false, &format!("chunk start {uid}"));
    assert!(out.is_empty() && err.is_empty(), "{out} {err}");
    let (out, err) = prompt_with_crew(true, "plan the next feature and run the tests");
    assert!(out.is_empty() && err.is_empty(), "{out} {err}");
}
