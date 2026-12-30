//! What a compacted session gets back: the open issues and todos it was working
//! with, since a summary keeps few row ids. fael lists only what it saw: the ones
//! this session opened by id since its last compaction, filed, or whose claim its
//! branch holds. Which of them still matters is the agent's call. Decisions and
//! notes stay out: replayed over 1189 past compactions (2026-12-30), 68% of the
//! work rows were opened again or closed within a day, 14% of the decisions, and
//! those come back at the edit of their file anyway.

use super::changed::own_row;
use super::say::{Kind, Line};
use super::state::note_seen;
use crate::core;
use std::collections::HashSet;
use std::path::Path;

/// The most rows listed, and the most ids the count line names.
const ROWS: usize = 5;
/// Seen-list prefix of a row the session opened by id.
const OPENED: &str = "~opened:";

/// The session read these rows by id (`find <id>`).
pub(super) fn note_opened(session: &str, root: &Path, ids: &[String]) {
    let keys: Vec<String> = ids.iter().map(|id| format!("{OPENED}{id}")).collect();
    note_seen(
        session,
        root,
        &keys.iter().map(String::as_str).collect::<Vec<_>>(),
    );
}

/// The line for the open rows `all`; `seen` is the seen list as the compaction
/// found it, `told` the ids this start already said. `None` = nothing to give back.
pub(super) fn line(
    log: &core::Log,
    all: &[&core::Row],
    seen: &str,
    told: &[String],
    session: &str,
    branch: Option<&str>,
) -> Option<Line> {
    let opened: HashSet<&str> = seen
        .lines()
        .filter_map(|l| l.strip_prefix(OPENED))
        .collect();
    let mine = |r: &core::Row| {
        opened.contains(r.id.as_str())
            || own_row(r, session)
            || (branch.is_some() && r.held() == branch)
    };
    let mut rows: Vec<&core::Row> = all
        .iter()
        .copied()
        .filter(|r| core::is_work(&r.kind) && !told.contains(&r.id) && mine(r))
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(core::fresh_ts(r)));
    let more = rows.split_off(rows.len().min(ROWS));
    if rows.is_empty() {
        return None;
    }
    let ab = core::abbrev(log);
    let mut text =
        "fael: open work this session opened, filed or holds — read one again: fael find <id>\n"
            .to_string();
    // titles only, so the budget is the outbox's: it cuts this line whole
    let list = core::render(log, &rows, usize::MAX);
    list.lines()
        .filter(|l| l.starts_with("- ["))
        .for_each(|l| text.push_str(&format!("{l}\n")));
    if !more.is_empty() {
        let ids: Vec<&str> = more.iter().take(ROWS).map(|r| ab.short(&r.id)).collect();
        text.push_str(&format!(
            "fael: +{} more: fael find {}\n",
            more.len(),
            ids.join(" ")
        ));
    }
    Some(Line {
        kind: Kind::Carried {
            ids: rows.iter().map(|r| r.id.clone()).collect(),
        },
        text,
    })
}
