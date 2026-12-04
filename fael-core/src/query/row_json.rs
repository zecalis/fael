//! Ledger/1 machine JSON (contract 5d): what `find --json` prints beside the row.
//! The state and the close note come from the same rule the lists use — never
//! a second one. Readers must ignore `fh`/`sha` (transport metadata, not facts).

use super::{closed, successors};
use crate::{Log, Row};
use std::collections::HashMap;

/// Why each closed row was closed — the close text, plus the commit the closer
/// stamped — for the full view: a list says `(closed)`, the body says why. A
/// compacted row carries its close as `closed.text` (the stamp is not folded).
pub(crate) fn close_notes(log: &Log) -> HashMap<&str, String> {
    let mut notes = HashMap::new();
    for c in &log.closes {
        let Some(id) = c.reference.as_deref() else {
            continue;
        };
        let sha = c.extra.get("sha").and_then(|v| v.as_str());
        let text = c.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let note = sha.map_or(text.clone(), |s| {
            format!("{text} ({})", &s[..s.len().min(7)])
        });
        notes.entry(id).or_insert(note);
    }
    for r in &log.rows {
        let folded = r.extra.get("closed").and_then(|c| c.get("text"));
        if let Some(t) = folded.and_then(|t| t.as_str()) {
            notes
                .entry(r.id.as_str())
                .or_insert_with(|| t.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    notes
}

/// Ledger/1 state for `find --json`: the same decision `render` uses, never a
/// second rule — a superseded row reads `superseded` even when also closed, a
/// retired note reads `dormant` (retired is crew-local chunk state, never a
/// ledger state; retired ids sit in `dormant` too).
pub fn row_state(log: &Log, id: &str) -> &'static str {
    if successors(log).contains_key(id) {
        "superseded"
    } else if closed(log).contains(id) {
        "closed"
    } else if log.dormant.contains(id) {
        "dormant"
    } else {
        "open"
    }
}

/// Why a closed row was closed, for `find --json`: the same note `--full`
/// prints as `closed: <text> (<sha>)`, or `None` when the row is not closed.
pub fn closed_why(log: &Log, id: &str) -> Option<String> {
    close_notes(log).get(id).cloned()
}

/// One `find --json` line: today's row object plus `state` and `closed_why`.
/// Additive only — every field of the row stays. Sets are built once per call.
pub fn json_line(log: &Log, row: &Row) -> String {
    json_lines(log, &[row]).trim_end().to_string()
}

/// Every `find --json` line for the page, one JSON object per line.
pub fn json_lines(log: &Log, rows: &[&Row]) -> String {
    let (shut, next, notes) = (closed(log), successors(log), close_notes(log));
    let mut out = String::new();
    for r in rows.iter().copied() {
        // shortcut: `Row` JSON must stay the log shape (to_line); state rides beside it
        let mut v = serde_json::to_value(r).expect("Row always serialises");
        let state = if next.contains_key(r.id.as_str()) {
            "superseded"
        } else if shut.contains(r.id.as_str()) {
            "closed"
        } else if log.dormant.contains(&r.id) {
            "dormant"
        } else {
            "open"
        };
        v["state"] = state.into();
        v["closed_why"] = notes
            .get(r.id.as_str())
            .cloned()
            .map_or(serde_json::Value::Null, serde_json::Value::String);
        out.push_str(&serde_json::to_string(&v).expect("Row always serialises"));
        out.push('\n');
    }
    out
}
