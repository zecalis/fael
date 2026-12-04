//! Calls back into `fael` (crate-cut, contract 5c/5d): the ledger's own
//! binary serves held text, the done gate, find/add/close JSON. `fael` sets
//! `FAEL_BIN` to itself when it hands a verb over; run bare, `fael` on PATH.

use std::io::Write;
use std::process::{Command, Stdio};

pub fn run(args: &[&str], stdin: &str) -> Result<String, String> {
    run_in(
        &std::env::current_dir().unwrap_or_else(|_| ".".into()),
        args,
        stdin,
    )
}

pub fn run_in(dir: &std::path::Path, args: &[&str], stdin: &str) -> Result<String, String> {
    let (ok, so, se) = run_raw(dir, args, stdin)?;
    match ok {
        true => {
            if !se.is_empty() {
                eprintln!("{se}");
            }
            Ok(so)
        }
        false => Err(se),
    }
}

fn run_raw(
    dir: &std::path::Path,
    args: &[&str],
    stdin: &str,
) -> Result<(bool, String, String), String> {
    let bin = std::env::var_os("FAEL_BIN")
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "fael".into());
    let mut child = Command::new(&bin)
        .args(args)
        .env("FAEL_FROM_CREW", "1")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("fael-crew: cannot run {}: {e}", bin.to_string_lossy()))?;
    let _ = child
        .stdin
        .take()
        .map(|mut i| i.write_all(stdin.as_bytes()));
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).trim().to_string(),
    ))
}

fn stdin_of(files: &[String], scope: &[String], linked: &[String]) -> String {
    let mut parts = vec![files.join("\n")];
    for (marker, ids) in [("---scope---", scope), ("---issues---", linked)] {
        if !ids.is_empty() {
            parts.push(format!("{marker}\n{}", ids.join("\n")));
        }
    }
    parts.retain(|p| !p.is_empty());
    parts.join("\n")
}

pub fn held(kind: &str, files: &[String], linked: &[String]) -> String {
    run(&["held", kind], &stdin_of(files, &[], linked)).unwrap_or_default()
}

/// `held done --json`: branch on `gate.refused`, never on prose (5c).
/// Returns the human text on ok; `Err` carries the gate text on refusal.
pub fn held_done_checked(
    files: &[String],
    scope: &[String],
    since: Option<&str>,
    linked: &[String],
) -> Result<String, String> {
    let stdin = stdin_of(files, scope, linked);
    let mut owned: Vec<String> = vec![];
    if let Some(s) = since {
        owned.push("--since".into());
        owned.push(s.into());
    }
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut full: Vec<&str> = vec!["held", "done", "--json"];
    full.extend(refs.iter().copied());
    // exit 1 is the gate itself: read the envelope from stdout either way.
    let dir = std::env::current_dir().unwrap_or_else(|_| ".".into());
    let (_, out, _) = run_raw(&dir, &full, &stdin).map_err(|e| format!("held --json: {e}"))?;
    let v: serde_json::Value =
        serde_json::from_str(&out).map_err(|e| format!("held --json unparseable: {e}"))?;
    let refused = v
        .get("gate")
        .and_then(|g| g.get("refused"))
        .and_then(|r| r.as_bool())
        .unwrap_or(false);
    if !refused {
        return Ok(v
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or_default()
            .to_string());
    }
    // Refused: the human prose carries the `fael close` lines callers match on —
    // branch on the JSON bool, but refuse with the prose (one extra spawn, rare path).
    let mut human: Vec<&str> = vec!["held", "done"];
    human.extend(refs.iter().copied());
    match run(&human, &stdin) {
        Ok(_) => Err("refused: linked issues still open".into()),
        Err(e) => Err(e),
    }
}

pub fn close(id: &str, why: &str) -> Result<(), String> {
    run(&["close", id, why, "--force"], "").map(|_| ())
}

/// Raw `fael find … --json` stdout for the ledger read.
pub fn run_find(args: &[&str]) -> Result<String, String> {
    run(args, "")
}

/// Raw `fael find … --json` in `dir`.
pub fn run_find_in(dir: &std::path::Path, args: &[&str]) -> Result<String, String> {
    run_in(dir, args, "")
}
