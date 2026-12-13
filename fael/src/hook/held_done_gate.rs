//! The done gate e2 rides on: linked ledger issues must be closed before a chunk
//! finishes, and open unlinked issues on the touched files are a warn. Crew knows
//! the linked ids (crew's chunk links) but not their state, so it asks here
//! through `fael held done` — no new command or flag, only this stdin/output
//! contract. Stdin is the files one per line (as before), then when crew links
//! issues a `---issues---` line and one linked id per line after it.

use crate::core;

/// The stdin separator between touched files and linked issue ids.
pub(crate) const LINKED_MARKER: &str = "---issues---";
/// The stdin separator before the chunk's declared scope lines (done only: start's
/// files already are the scope).
pub(crate) const SCOPE_MARKER: &str = "---scope---";

/// Parsed `fael held` stdin.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Input {
    pub files: Vec<String>,
    pub scope: Vec<String>,
    pub linked: Vec<String>,
}

/// Split raw stdin into files, scope and linked issue ids. No marker = old
/// callers: every line is a file, no scope, no linked check.
pub(crate) fn parse_stdin(raw: &str) -> Input {
    let mut inp = Input::default();
    let mut section = 0; // 0 files, 1 scope, 2 linked
    for line in raw.lines() {
        match line.trim() {
            SCOPE_MARKER => section = 1,
            LINKED_MARKER => section = 2,
            "" => {}
            _ if section == 0 => inp.files.push(line.to_string()),
            tok => [&mut inp.files, &mut inp.scope, &mut inp.linked][section].push(tok.to_string()),
        }
    }
    inp
}

/// True for a row neither closed nor superseded.
fn open(log: &core::Log, id: &str) -> bool {
    !core::closed(log).contains(id) && !core::superseded(log).contains(id)
}

/// The linked ids still open as ledger issues, in link order. Unresolvable or
/// non-issue rows are not open (crew validated kind at link time).
pub(crate) fn linked_open<'a>(log: &'a core::Log, linked: &[String]) -> Vec<&'a core::Row> {
    let mut out = Vec::new();
    for id in linked {
        let row = log
            .rows
            .iter()
            .find(|r| r.id == *id)
            .map_or_else(|| core::resolve_row(log, id).ok(), Some);
        if let Some(r) = row
            && core::is_work(&r.kind)
            && open(log, &r.id)
            && !out.iter().any(|o: &&core::Row| o.id == r.id)
        {
            out.push(r);
        }
    }
    out
}

/// Open unlinked issues naming a file of `files`, whenever filed — an older one
/// on the same files is as unfinished as one filed this run. Ledger order, so the
/// warn reads oldest first. `issue` only: each line offers `chunk edit --issue`,
/// and fael crew links nothing else yet.
pub(crate) fn unlinked_open<'a>(
    log: &'a core::Log,
    files: &[String],
    linked: &[String],
) -> Vec<&'a core::Row> {
    if files.iter().all(|f| f.trim().is_empty()) {
        return vec![];
    }
    log.rows
        .iter()
        .filter(|r| r.kind == "issue" && open(log, &r.id))
        .filter(|r| !linked.contains(&r.id))
        .filter(|r| core::overlap(&r.files, files))
        .collect()
}

/// Refuse text for linked issues that are still open, with one copyable
/// `fael close <id> "..."` per row. Takes the rows `linked_open` found, so the
/// verdict and its text can never disagree.
pub(crate) fn gate_text(open: &[&core::Row]) -> String {
    let mut s = String::from("linked issues still open — close each before done:\n");
    for r in open {
        s.push_str(&format!(
            "open linked issue {} \"{}\" — close it first: fael close {} \"...\"\n",
            r.id,
            r.title.clone().unwrap_or_else(|| r.display_title()),
            r.id
        ));
    }
    s
}

/// One entry per open unlinked issue on the touched files and the chunk's scope
/// (capped, then one `+N more` entry). Empty when none — a hint, never a refusal.
/// Each element is a whole line, no newline: `--json` carries them as `warnings[]`.
pub(crate) fn warn_lines(log: &core::Log, files: &[String], linked: &[String]) -> Vec<String> {
    let found = unlinked_open(log, files, linked);
    let mut out: Vec<String> = found
        .iter()
        .take(START_ISSUES_MAX)
        .map(|r| {
            format!(
                "warn: open issue {} \"{}\" on {} not linked to this chunk — fael find {}",
                r.id,
                r.title.clone().unwrap_or_else(|| r.display_title()),
                r.files.join(","),
                r.id
            )
        })
        .collect();
    if found.len() > START_ISSUES_MAX {
        out.push(more_line(found.len(), files));
    }
    out
}

fn more_line(found: usize, files: &[String]) -> String {
    format!(
        "+{} more: fael find --files {} --kind issue",
        found - START_ISSUES_MAX,
        files.join(",")
    )
}

/// `warn_lines`, one per line.
pub(crate) fn warn_text(log: &core::Log, files: &[String], linked: &[String]) -> String {
    lines_text(&warn_lines(log, files, linked))
}

fn lines_text(lines: &[String]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

const START_ISSUES_MAX: usize = 5;

/// `chunk start`: one entry per open issue on files under the scope that the chunk
/// does not link, newest first, each with the call that links it; `{uid}` is the
/// caller's to fill. Empty when none. A fact list — fael never says an issue is the
/// chunk's to fix. No header, no newline: `--json` carries them as `warnings[]`.
pub(crate) fn start_lines(log: &core::Log, scope: &[String], linked: &[String]) -> Vec<String> {
    let found = unlinked_open(log, scope, linked);
    let mut out: Vec<String> = found
        .iter()
        .rev()
        .take(START_ISSUES_MAX)
        .map(|r| {
            format!(
                "- {} \"{}\" — link: fael chunk edit {{uid}} --issue +{}",
                r.id,
                r.title.clone().unwrap_or_else(|| r.display_title()),
                r.id
            )
        })
        .collect();
    if found.len() > START_ISSUES_MAX {
        out.push(more_line(found.len(), scope));
    }
    out
}

/// `start_lines` under their header; empty when none.
pub(crate) fn start_text(log: &core::Log, scope: &[String], linked: &[String]) -> String {
    let lines = start_lines(log, scope, linked);
    if lines.is_empty() {
        return String::new();
    }
    format!(
        "\nopen issues on this scope (not linked):\n{}",
        lines_text(&lines)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Log, Row};

    fn issue(id: &str, file: &str) -> Row {
        Row {
            id: id.into(),
            kind: "issue".into(),
            files: vec![file.into()],
            title: Some(format!("title {id}")),
            ts: "2026-11-01T00:00:00Z".into(),
            ..Row::default()
        }
    }

    #[test]
    fn stdin_without_marker_is_files_only() {
        let inp = parse_stdin("src/a.rs\nsrc/b.rs");
        assert_eq!(inp.files, vec!["src/a.rs", "src/b.rs"]);
        assert!(inp.linked.is_empty() && inp.scope.is_empty());
    }

    #[test]
    fn stdin_with_marker_splits_linked_ids() {
        let inp = parse_stdin("src/a.rs\n---scope---\nsrc/\n---issues---\n01AAA\n01BBB\n");
        assert_eq!(inp.files, vec!["src/a.rs"]);
        assert_eq!(inp.scope, vec!["src/"]);
        assert_eq!(inp.linked, vec!["01AAA", "01BBB"]);
    }

    #[test]
    fn linked_open_names_only_open_issues_with_a_close_command() {
        let open = issue("01OPEN0000000000000000000001", "src/a.rs");
        let shut = issue("01SHUT0000000000000000000001", "src/a.rs");
        let log = Log {
            rows: vec![open.clone(), shut.clone()],
            closes: vec![Row::close("t", &shut.id, "done")],
            ..Log::default()
        };
        let ids = vec![open.id.clone(), shut.id.clone(), "01MISSING".into()];
        let found = linked_open(&log, &ids);
        assert_eq!(found, vec![&open]);
        let err = gate_text(&found);
        assert!(
            err.contains(&format!("fael close {} \"...\"", open.id)),
            "{err}"
        );
        assert!(!err.contains(&shut.id), "{err}");
        assert!(linked_open(&log, std::slice::from_ref(&shut.id)).is_empty());
        assert!(linked_open(&log, &[]).is_empty());
    }

    #[test]
    fn unlinked_warn_lists_open_unlinked_on_the_files_only() {
        let linked = issue("01LINK0000000000000000000001", "src/a.rs");
        let fresh = issue("01FRESH000000000000000000001", "src/a.rs");
        let other = issue("01OTHER000000000000000000001", "src/b.rs");
        let mut todo = issue("01TODO0000000000000000000001", "src/a.rs");
        todo.kind = "todo".into();
        let log = Log {
            rows: vec![linked.clone(), fresh.clone(), other.clone(), todo.clone()],
            ..Log::default()
        };
        let files = vec!["src/a.rs".to_string()];
        let warn = warn_text(&log, &files, std::slice::from_ref(&linked.id));
        assert!(!warn.contains(&todo.id), "crew cannot link a todo: {warn}");
        assert!(warn.contains(&fresh.id), "{warn}");
        assert!(warn.contains("fael find"), "{warn}");
        assert!(!warn.contains(&linked.id), "linked stays out: {warn}");
        assert!(!warn.contains(&other.id), "other files stay out: {warn}");
        assert!(warn_text(&log, &[], std::slice::from_ref(&linked.id)).is_empty());
    }

    #[test]
    fn start_text_names_newest_five_unlinked_then_a_count() {
        let rows: Vec<Row> = (0..7)
            .map(|i| issue(&format!("01ISS{i:023}"), "w/a.rs"))
            .collect();
        let linked = rows[6].id.clone();
        let log = Log {
            rows,
            ..Log::default()
        };
        let t = start_text(&log, &["w/".to_string()], std::slice::from_ref(&linked));
        assert!(t.contains("open issues on this scope"), "{t}");
        assert!(t.contains("--issue +01ISS00000000000000000000005"), "{t}");
        assert!(!t.contains(&linked), "linked stays out: {t}");
        assert!(
            !t.contains("01ISS00000000000000000000000"),
            "oldest cut: {t}"
        );
        assert!(
            t.contains("+1 more: fael find --files w/ --kind issue"),
            "{t}"
        );
        assert!(start_text(&log, &["x/".to_string()], &[]).is_empty());
    }

    #[test]
    fn lines_are_whole_entries_and_text_is_their_join() {
        let rows: Vec<Row> = (0..7)
            .map(|i| issue(&format!("01ISS{i:023}"), "w/a.rs"))
            .collect();
        let log = Log {
            rows,
            ..Log::default()
        };
        let scope = vec!["w/".to_string()];
        for lines in [
            warn_lines(&log, &scope, &[]),
            start_lines(&log, &scope, &[]),
        ] {
            // five entries then the one `+N more` entry; no header, blank or newline
            assert_eq!(lines.len(), START_ISSUES_MAX + 1, "{lines:?}");
            assert!(lines.iter().all(|l| !l.is_empty() && !l.contains('\n')));
            assert!(lines[START_ISSUES_MAX].starts_with("+2 more:"), "{lines:?}");
        }
        assert!(
            warn_lines(&log, &scope, &[])
                .iter()
                .take(5)
                .all(|l| l.starts_with("warn: "))
        );
        assert_eq!(
            warn_text(&log, &scope, &[]),
            lines_text(&warn_lines(&log, &scope, &[]))
        );
        assert!(start_lines(&log, &["x/".to_string()], &[]).is_empty());
    }
}
