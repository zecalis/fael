//! Held ask (PLAN-fael-row-retire): an open decision or note — any writer —
//! naming a file whose file moved since the row was written may still be true,
//! be what the code holds now, or be wrong. The agent judges — fael only names
//! the pair it saw, and an unjudged row stays active. `fael chunk done` prints
//! it over the files the chunk touched (w2); `fael chunk start` over the files
//! under the chunk's scope (c3); `fael add` over the new row's files (c2).
//! There is no push at Stop (decision 01M5H5AQV): that path said 168 asks for
//! 1 useful retire.

use super::changed::{Blobs, moved, own_row, user_note};
use super::state::{session_key, state_dir};
use crate::core;
use std::path::{Path, PathBuf};

/// `chunk done` names more: its diff is the whole chunk, not one session's turn.
const DONE_MAX: usize = 5;

/// `chunk start` names fewer than done: it comes before the work, when an agent
/// reads a brief and will not judge five rows it has not touched yet.
const START_MAX: usize = 3;
/// Rows `chunk start` already named, machine-local like `held-shown`.
const START_SHOWN: &str = "start-shown";

/// `fael add` names fewer: the row's own files, not the chunk's diff.
const ADD_MAX: usize = 3;

/// Per-session file of where each retired row was shown: one
/// `<source>\t<id>` line each (`held`, `done`, later `add`/`start`). Keyed
/// by `session_key` of `session_id`, so a transcript path and its stem
/// meet — the push speaks the former, `writer_session` the latter. Fail open
/// everywhere: an unreadable file is no sources, an unwritable one drops.
pub(crate) fn shown_path(session: &str, root: &Path) -> PathBuf {
    let id = super::state::session_id(session);
    let key = session_key(&format!("{id}\0{}", root.to_string_lossy()));
    state_dir().join("sessions").join(format!("{key}.shown"))
}

/// Append one `<source>\t<id>` line per id. No-op on empty session or ids.
pub(crate) fn record_shown(session: &str, root: &Path, source: &str, ids: &[String]) {
    if session.is_empty() || ids.is_empty() {
        return;
    }
    let p = shown_path(session, root);
    if p.parent()
        .is_none_or(|d| std::fs::create_dir_all(d).is_err())
    {
        return;
    }
    let body: String = ids.iter().map(|id| format!("{source}\t{id}\n")).collect();
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p)
        .and_then(|mut f| {
            use std::io::Write;
            f.write_all(body.as_bytes())
        });
}

/// Sorted unique sources that named `target` in this session's shown file.
pub(crate) fn shown_for(session: &str, root: &Path, target: &str) -> Vec<String> {
    let Ok(s) = std::fs::read_to_string(shown_path(session, root)) else {
        return vec![];
    };
    let mut out: Vec<String> = s
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(_, id)| *id == target)
        .map(|(src, _)| src.to_string())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// True for a row neither closed nor superseded.
pub(super) fn active(log: &core::Log) -> impl Fn(&str) -> bool {
    let (closed, gone) = (core::closed(log), core::superseded(log));
    move |id| !closed.contains(id) && !gone.contains(id)
}

/// Each active decision or note naming a file of `edited` that moved since the
/// row was written, with that file: `session`'s own rows first, then log order.
/// Issues stay out — they have the edit ask.
pub(crate) fn pairs<'a>(
    log: &'a core::Log,
    root: &Path,
    al: &core::Aliases,
    session: &str,
    edited: &[String],
) -> Vec<(&'a core::Row, String)> {
    let active = active(log);
    let mut blobs = Blobs::new();
    let mut found: Vec<(&core::Row, String)> = log
        .rows
        .iter()
        .filter(|r| matches!(r.kind.as_str(), "decision" | "note") && active(&r.id))
        .filter_map(|r| Some((r, moved(r, root, al, edited, &mut blobs)?)))
        .collect();
    found.sort_by_key(|(r, _)| !own_row(r, session));
    found
}

/// One line per row with its three verdicts ready to run (short ids); a
/// `from: user` row says to ask the user first; the chain hint once when there
/// are several.
pub(crate) fn text(log: &core::Log, rows: &[(&core::Row, String)]) -> String {
    text_with(log, rows, &[])
}

/// `text`, with `extra[i]` (evidence lines) right under row `i`'s line.
fn text_with(log: &core::Log, rows: &[(&core::Row, String)], extra: &[String]) -> String {
    let ab = core::abbrev(log);
    let mut out = String::new();
    for (i, (r, f)) in rows.iter().enumerate() {
        let (id, user) = (ab.short(&r.id), user_note(std::iter::once(*r)));
        let title = r
            .title
            .as_deref()
            .map(|t| format!(" \"{t}\""))
            .unwrap_or_default();
        out.push_str(&format!(
            "fael: {} {id}{title} — `{f}` changed since it was written · still true? fael bump {id} --why \"still holds: <what in `{f}` says so>\" (unrelated edit: --why \"unrelated edit\") · the code holds it? fael close {id} \"now in `{f}`\" · wrong now? re-file with --supersedes {id}{user}\n",
            r.kind
        ));
        out.push_str(extra.get(i).map_or("", String::as_str));
    }
    if rows.len() > 1 {
        out.push_str("fael: chain several in one shell call with &&\n");
    }
    out
}

/// `fael chunk done`: the held text over the files the chunk touched, at most
/// `DONE_MAX` rows (never-shown first, see `held_rotate`), then where the rest are. Empty when none.
pub(crate) fn done_text(r: &crate::Repo, files: &[String], since: Option<i64>) -> String {
    let mut log = crate::read(r);
    super::changed::mark_dormant(r, &mut log);
    let al = crate::aliases::load(r, &log, true);
    let mut found = select(&log, &r.root, &al, files, "");
    let seen = super::held_rotate::load(&r.root);
    // `since` = the chunk's start: a row named at or after it was shown by this
    // chunk's `start`, so done does not repeat it. None keeps every row.
    if let Some(t) = since {
        found.retain(|(w, _)| seen.get(&w.id).is_none_or(|&ms| (ms as i64) < t));
    }
    super::held_rotate::order(&mut found, &seen);
    let (head, rest) = found.split_at(found.len().min(DONE_MAX));
    // e3 one-line done: nothing stale — one line with the find command, never
    // silence and never the per-row noise. No files named (no diff) stays silent.
    if head.is_empty() && rest.is_empty() {
        let listed: Vec<&str> = files
            .iter()
            .map(String::as_str)
            .filter(|f| !f.trim().is_empty())
            .collect();
        if listed.is_empty() {
            return String::new();
        }
        let n = super::held_evidence::touching_open(&log, files);
        let rows = if n == 1 {
            "1 open row touches".to_string()
        } else {
            format!("{n} open rows touch")
        };
        return format!(
            "{rows} edited files - none stale; fael find --files {}\n",
            listed.join(",")
        );
    }
    let ev = super::held_evidence::lines(&log, &r.root, &al, head);
    let mut out = text_with(&log, head, &ev);
    out.push_str(&more_line(rest));
    // r1: stamp what this output showed, so a later retire names it — the
    // head only, never the `+N more` tail. The writer session is the caller's
    // (fail open: none outside one).
    let ids: Vec<String> = head.iter().map(|(w, _)| w.id.clone()).collect();
    super::held_rotate::stamp(&r.root, &ids);
    if !head.is_empty()
        && let Some(s) = crate::session::writer_session(&r.root)
    {
        record_shown(&s, &r.root, "done", &ids);
    }
    out
}

/// `fael chunk start` (plan fael-row-retire c3): the same held text over the
/// files under the chunk's declared scope — the one moment every dev chunk
/// passes. `scope` holds the declared scope lines (dirs or files); a row
/// counts when one of its files sits under the scope on a `/` boundary.
/// Same selection and wording as `done_text` (`select` + `text` + `more_line`),
/// at most `START_MAX` rows, then where the rest are. Closed-issue recall
/// (`recall_text`, e1) rides below the held rows. Silent when none. Never
/// blocks start, never closes anything.
pub(crate) fn start_text(r: &crate::Repo, scope: &[String]) -> String {
    use std::collections::HashSet;
    if scope.is_empty() {
        return String::new();
    }
    let mut log = crate::read(r);
    super::changed::mark_dormant(r, &mut log);
    let al = crate::aliases::load(r, &log, true);
    // the scope names dirs (`w/`) while a row names files (`w/a.rs`): the
    // edited set is the row files under the scope, so `pairs` (exact match)
    // sees the same rows `overlap` would.
    let mut seen = HashSet::new();
    let mut edited: Vec<String> = vec![];
    for row in &log.rows {
        for f in &row.files {
            if crate::core::overlap(std::slice::from_ref(f), scope) && seen.insert(f.clone()) {
                edited.push(f.clone());
            }
        }
    }
    if edited.is_empty() {
        return String::new();
    }
    let mut found = select(&log, &r.root, &al, &edited, "");
    // said once at start: a row an earlier start named is not named again — the
    // edit push and `done` still ask, where the touched file is known
    let said = super::held_rotate::load_in(&r.root, START_SHOWN);
    found.retain(|(w, _)| !said.contains_key(&w.id));
    super::held_rotate::order(&mut found, &super::held_rotate::load(&r.root));
    let (head, rest) = found.split_at(found.len().min(START_MAX));
    let ev = super::held_evidence::lines(&log, &r.root, &al, head);
    let mut out = text_with(&log, head, &ev);
    // e1 same-bug link: closed issues under this scope plus rows that follow
    // one elsewhere — the decision-time recall `add` used to carry alone
    out.push_str(&super::held_recall::recall_text(r, scope));
    // the scope, not every file under it: a wide scope made this line dozens of paths long
    if !rest.is_empty() {
        out.push_str(&format!(
            "+{} more: fael find --files {}\n",
            rest.len(),
            scope.join(",")
        ));
    }
    // r1: stamp what this output showed under `start`, so a later retire of
    // one of these rows carries `shown: ["start", …]` — head only, fail open.
    let ids: Vec<String> = head.iter().map(|(w, _)| w.id.clone()).collect();
    super::held_rotate::stamp(&r.root, &ids);
    super::held_rotate::stamp_in(&r.root, START_SHOWN, &ids);
    if !head.is_empty()
        && let Some(s) = crate::session::writer_session(&r.root)
    {
        record_shown(&s, &r.root, "start", &ids);
    }
    out
}

/// `fael add` (CLI and MCP): the held text over the files the new row was
/// filed on, at most `ADD_MAX` rows, then where the rest are — the same
/// selection `done_text` uses, never a second one. Empty when none. The new
/// row itself is excluded: add never asks about what it just wrote.
///
/// Command output, not a hook line (no Outbox kind): the caller prints the
/// returned text after the add result. Each named row is stamped shown
/// `add`, so a later close/bump of it carries `shown: ["add", …]`, and
/// A row already
/// shown this session (held, done, start or an earlier add) is not named
/// again.
pub(crate) fn add_text(r: &crate::Repo, files: &[String], exclude: &str) -> String {
    let mut log = crate::read(r);
    let al = crate::aliases::cached(r, &log).unwrap_or_default();
    super::changed::mark_dormant_with(r, &mut log, &al);
    let mut found = select(&log, &r.root, &al, files, exclude);
    // once per session per row: a row this session was already shown is done
    if let Some(s) = crate::session::writer_session(&r.root) {
        found.retain(|(w, _)| shown_for(&s, &r.root, &w.id).is_empty());
    }
    let (head, rest) = found.split_at(found.len().min(ADD_MAX));
    if head.is_empty() {
        return String::new();
    }
    let mut out = text(&log, head);
    out.push_str(&more_line(rest));
    let ids: Vec<String> = head.iter().map(|(w, _)| w.id.clone()).collect();
    if let Some(s) = crate::session::writer_session(&r.root) {
        record_shown(&s, &r.root, "add", &ids);
    }
    out
}

/// The open decisions/notes `done_text` and `add_text` share: any writer's,
/// on a file of `files`, whose stamped blob differs from disk, live only
/// (dormant rows stay out), minus `exclude` (add's own new row). Issues stay
/// out — they have the edit ask.
fn select<'a>(
    log: &'a core::Log,
    root: &Path,
    al: &core::Aliases,
    files: &[String],
    exclude: &str,
) -> Vec<(&'a core::Row, String)> {
    let mut found = pairs(log, root, al, "", files);
    // decision 01M5528X: dormant rows stay out of these lists
    found.retain(|(w, _)| !log.dormant.contains(&w.id) && w.id != exclude);
    found
}

/// `+N more: fael find --files …` over the unshown tail, or empty.
fn more_line(rest: &[(&core::Row, String)]) -> String {
    if rest.is_empty() {
        return String::new();
    }
    let mut more: Vec<&str> = rest.iter().map(|(_, f)| f.as_str()).collect();
    more.sort_unstable();
    more.dedup();
    format!(
        "+{} more: fael find --files {}\n",
        rest.len(),
        more.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Held selection (plan fael-row-retire w1): open decisions and notes, any
    /// writer, on an edited file — never an issue, a closed or superseded row, or
    /// a row whose file was not edited; nothing edited is silent.
    #[test]
    fn held_names_only_open_decisions_and_notes_on_edited_files() {
        use crate::core::{Log, Row};
        let row = |id: &str, kind: &str, file: &str| Row {
            id: id.into(),
            kind: kind.into(),
            files: vec![file.into()],
            ..Row::default()
        };
        let mut closed = row("01CLOSED", "decision", "a.rs");
        closed.extra.insert("closed".into(), true.into());
        let newer = Row {
            supersedes: Some("01OLD".into()),
            ..row("01NEWER", "decision", "a.rs")
        };
        let log = Log {
            rows: vec![
                row("01DEC", "decision", "a.rs"),
                row("01NOTE", "note", "a.rs"),
                row("01ISSUE", "issue", "a.rs"),
                row("01OLD", "decision", "a.rs"),
                newer,
                closed,
                row("01OTHER", "decision", "b.rs"),
            ],
            ..Log::default()
        };
        let a = crate::hook::say_contract::seen("a.rs");
        std::fs::create_dir_all(a.parent().unwrap()).unwrap();
        std::fs::write(&a, "x").unwrap();
        let (root, al) = (a.parent().unwrap(), crate::core::Aliases::default());
        let ids = |edited: &[String]| -> Vec<String> {
            let found = pairs(&log, root, &al, "", edited);
            found.iter().map(|(r, _)| r.id.clone()).collect()
        };
        assert_eq!(ids(&["a.rs".into()]), ["01DEC", "01NOTE", "01NEWER"]);
        assert!(ids(&[]).is_empty() && text(&log, &[]).is_empty());
        let _ = std::fs::remove_dir_all(root);
    }
}
