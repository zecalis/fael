//! Ledger/1 machine JSON (contract 5d): what `find --json` prints beside the row.
//! The state and the close note come from the same rule the lists use — never
//! a second one. Readers must ignore `fh`/`sha` (transport metadata, not facts).

use super::{closed, successors};
use crate::{Log, Row};
use std::collections::{HashMap, HashSet};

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
    state_of(&closed(log), &successors(log), &log.dormant, id)
}

/// The one precedence both `row_state` and `json_lines` read — sets built once
/// per call, so the rule can never diverge between the two.
fn state_of(
    shut: &HashSet<&str>,
    next: &HashMap<&str, &str>,
    dormant: &HashSet<String>,
    id: &str,
) -> &'static str {
    if next.contains_key(id) {
        "superseded"
    } else if shut.contains(id) {
        "closed"
    } else if dormant.contains(id) {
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
        v["state"] = state_of(&shut, &next, &log.dormant, r.id.as_str()).into();
        v["closed_why"] = notes
            .get(r.id.as_str())
            .cloned()
            .map_or(serde_json::Value::Null, serde_json::Value::String);
        out.push_str(&serde_json::to_string(&v).expect("Row always serialises"));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Row;

    fn row(id: &str) -> Row {
        Row {
            id: id.into(),
            kind: "issue".into(),
            files: vec!["src/a.rs".into()],
            text: "some body".into(),
            ..Row::default()
        }
    }

    /// The whole 5d table in one log: open, closed, dormant (incl. retired),
    /// superseded — and superseded winning over closed, as the lists show it.
    #[test]
    fn state_table_matches_the_lists() {
        let shut = row("01SHUT0000000000000000000001");
        let old = row("01OLD00000000000000000000001");
        let mut new = row("01NEW0000000000000000000001");
        new.supersedes = Some(old.id.clone());
        let mut log = Log {
            rows: vec![
                row("01OPEN000000000000000000001"),
                shut.clone(),
                old.clone(),
                new,
            ],
            closes: vec![
                Row::close("t", &shut.id, "fixed it"),
                Row::close("t", &old.id, "repeat, fixed in newer"),
            ],
            dormant: ["01DORM000000000000000000001".to_string()]
                .into_iter()
                .collect(),
            ..Log::default()
        };
        log.rows.push(row("01DORM000000000000000000001"));
        // retired ids sit in dormant too — they read dormant, never retired
        log.dormant
            .insert("01RETR000000000000000000001".to_string());
        log.retired
            .insert("01RETR000000000000000000001".to_string());
        log.rows.push(row("01RETR000000000000000000001"));

        for (id, want) in [
            ("01OPEN000000000000000000001", "open"),
            ("01SHUT0000000000000000000001", "closed"),
            ("01DORM000000000000000000001", "dormant"),
            ("01RETR000000000000000000001", "dormant"),
            ("01OLD00000000000000000000001", "superseded"),
        ] {
            assert_eq!(row_state(&log, id), want, "{id}");
        }
        // the close note rides along, open rows carry null
        assert_eq!(
            closed_why(&log, "01SHUT0000000000000000000001").as_deref(),
            Some("fixed it")
        );
        assert!(closed_why(&log, "01OPEN000000000000000000001").is_none());
        let lines = json_lines(&log, &log.rows.iter().collect::<Vec<_>>());
        assert_eq!(lines.lines().count(), log.rows.len());
        for line in lines.lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            assert!(v.get("state").and_then(|s| s.as_str()).is_some(), "{line}");
            assert!(v.get("closed_why").is_some(), "{line}");
        }
    }

    /// A writer's unknown `state` / `closed_why` key lives in `extra`; the
    /// derived value wins, so a reader never sees a forged verdict.
    #[test]
    fn derived_fields_win_over_extra_keys() {
        let mut r = row("01FORGE000000000000000000001");
        r.extra.insert("state".into(), "closed".into());
        r.extra.insert("closed_why".into(), "forged".into());
        let log = Log {
            rows: vec![r.clone()],
            ..Log::default()
        };
        let v: serde_json::Value = serde_json::from_str(json_line(&log, &r).as_str()).unwrap();
        assert_eq!(v["state"], "open", "{v}");
        assert!(v["closed_why"].is_null(), "{v}");
    }
}
