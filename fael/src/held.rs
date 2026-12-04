//! `fael held start|done` (hidden): the text `fael-crew` prints in the middle of `chunk start`
//! and `chunk done` — contracts and the open rows on the chunk's files, with their verdicts.
//! It needs this binary's session state and said-once outbox, so fael-crew asks (FAEL_BIN)
//! instead of copying it. Files arrive one per line on stdin; when the chunk links ledger
//! issues, a `---issues---` line follows the files and one linked id per line after it
//! (e2: the done gate's only new input — no new command or flag); done also takes a
//! `---scope---` section before it, the chunk's declared scope lines. Stdout is the finished
//! text; a done with linked issues still open is an error naming each `fael close`.
//! With `--json` stdout is exactly one object
//! `{v:1, text, warnings[], gate:{refused, unclosed[]}}` (contract 5c) and a gate
//! refusal keeps exit 1; stdin also accepts one JSON object
//! `{files[], scope[], linked[], since?}` beside the marker lines.

use crate::{core, hook};
use std::collections::HashSet;
use std::io::Read;
use std::process::ExitCode;

pub(crate) fn cmd(kind: &str, since: Option<String>, json: bool) -> Result<ExitCode, String> {
    let r = crate::repo()?;
    let mut raw = String::new();
    std::io::stdin()
        .read_to_string(&mut raw)
        .map_err(|e| format!("held: stdin: {e}"))?;
    let (files, scope, linked, stdin_since) = parse_input(&raw)?;
    let since = since.or(stdin_since);
    match kind {
        "start" => {
            let mut text = contracts(&r, &files);
            text.push_str(&hook::held_start(&r, &files));
            let log = crate::read(&r);
            let warn = hook::held_done_gate::start_text(&log, &files, &linked);
            text.push_str(&warn);
            if !json {
                print!("{text}");
                return Ok(ExitCode::SUCCESS);
            }
            println!("{}", json_out(text, &warn, false, &[]));
        }
        "done" => {
            let since = since.as_deref().and_then(core::ts_ms);
            let log = crate::read(&r);
            let unclosed: Vec<String> = hook::held_done_gate::linked_open(&log, &linked)
                .iter()
                .map(|r| r.id.clone())
                .collect();
            if !unclosed.is_empty() {
                if !json {
                    return Err(hook::held_done_gate::gate_error(&log, &linked)
                        .expect("linked open rows refuse"));
                }
                // the machine shape refuses the same way: gate names the rows, exit 1
                println!("{}", json_out(String::new(), "", true, &unclosed));
                return Ok(ExitCode::FAILURE);
            }
            let mut text = hook::held_text(&r, &files, since);
            text.push_str(&hook::held_own_notes(&r, since));
            let log = crate::read(&r);
            let both: Vec<String> = files.iter().chain(&scope).cloned().collect();
            let warn = hook::held_done_gate::warn_text(&log, &both, &linked);
            text.push_str(&warn);
            if !json {
                print!("{text}");
                return Ok(ExitCode::SUCCESS);
            }
            println!("{}", json_out(text, &warn, false, &[]));
        }
        _ => return Err(format!("held: unknown kind {kind:?} — start|done")),
    }
    Ok(ExitCode::SUCCESS)
}

/// Marker lines or one JSON object `{files[], scope[], linked[], since?}` —
/// whichever the caller sent. JSON `since` loses to the `--since` flag.
type HeldInput = (Vec<String>, Vec<String>, Vec<String>, Option<String>);
fn parse_input(raw: &str) -> Result<HeldInput, String> {
    if raw.trim_start().starts_with('{') {
        let v: serde_json::Value =
            serde_json::from_str(raw).map_err(|e| format!("held: stdin JSON: {e}"))?;
        // a present-but-wrong-typed field is a reject, never a silent drop:
        // dropping `linked` would pass the done gate with an open linked issue
        let strs = |k: &str| -> Result<Vec<String>, String> {
            match v.get(k) {
                None | Some(serde_json::Value::Null) => Ok(vec![]),
                Some(a) => a
                    .as_array()
                    .ok_or_else(|| format!("held: stdin JSON: {k:?} must be an array of strings"))?
                    .iter()
                    .map(|s| {
                        s.as_str().map(String::from).ok_or_else(|| {
                            format!("held: stdin JSON: {k:?} must be an array of strings")
                        })
                    })
                    .collect(),
            }
        };
        let since = match v.get("since") {
            None | Some(serde_json::Value::Null) => None,
            Some(s) => Some(
                s.as_str()
                    .map(String::from)
                    .ok_or("held: stdin JSON: \"since\" must be a string")?,
            ),
        };
        return Ok((strs("files")?, strs("scope")?, strs("linked")?, since));
    }
    let hook::held_done_gate::Input {
        files,
        scope,
        linked,
    } = hook::held_done_gate::parse_stdin(raw);
    Ok((files, scope, linked, None))
}

/// One JSON envelope (contract 5c): the human text, the warn lines beside it,
/// and the gate verdict — crew branches on the bool, never scans prose.
fn json_out(text: String, warn: &str, refused: bool, unclosed: &[String]) -> String {
    let warnings: Vec<&str> = warn.lines().filter(|l| !l.trim().is_empty()).collect();
    serde_json::json!({
        "v": 1,
        "text": text,
        "warnings": warnings,
        "gate": {"refused": refused, "unclosed": unclosed},
    })
    .to_string()
}

/// Each open `contract:*` row whose files overlap a started chunk's scope (the board's
/// prefix rule), as `id title` + body after the brief; none → no heading. fael never builds
/// a contract or a scope from brief text.
fn contracts(r: &crate::Repo, scope: &[String]) -> String {
    if scope.is_empty() {
        return String::new();
    }
    let mut log = crate::read(r);
    hook::mark_dormant(r, &mut log);
    let hide = core::closed(&log);
    let hide: HashSet<&str> = hide.union(&core::superseded(&log)).copied().collect();
    let rows: Vec<_> = log
        .rows
        .iter()
        .filter(|w| w.key.as_deref().is_some_and(|k| k.starts_with("contract:")))
        .filter(|w| !hide.contains(w.id.as_str()) && !log.dormant.contains(&w.id))
        .filter(|w| core::overlap(&w.files, scope))
        .collect();
    if rows.is_empty() {
        return String::new();
    }
    let mut out = String::from("\ncontracts:\n");
    for w in rows {
        let title = w
            .title
            .as_deref()
            .map(|t| format!("{t}\n"))
            .unwrap_or_default();
        out.push_str(&format!(
            "> {}\n",
            format!("{} {title}{}", w.id, w.text).replace('\n', "\n> ")
        ));
    }
    out
}
