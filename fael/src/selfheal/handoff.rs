//! The hand-off slot (decision product:handoff): a `:handoff` key holds the
//! one note-or-todo that says where work stopped. Saving again replaces it,
//! across those two kinds — so a todo no longer lands beside the note it
//! meant to replace. A todo-involved replacement is the new capability, so it
//! carries the guards a note re-save never had: the row must be filed on this
//! branch and not addressed to someone else. A note over a note keeps the key
//! identity rule exactly as before.

use super::evidence::{Candidate, Rel};
use crate::core;

fn slot_kind(kind: &str) -> bool {
    matches!(kind, "note" | "todo")
}

/// `old` fills the slot that `row` saves again: a hand-off key, and a note or
/// todo on each side. An issue, a decision and any other key never do.
pub(super) fn slot(row: &core::Row, old: &core::Row) -> bool {
    core::is_handoff(row) && slot_kind(&row.kind) && slot_kind(&old.kind)
}

/// Why one of my own rows in the slot stays open beside `row` instead of
/// being replaced: filed on another branch, or addressed to a different
/// person than `row` is. `None` = it is a re-save. A re-save with no
/// addressee replaces an addressed row (`fael restore` undoes it).
pub(super) fn kept(c: &Candidate, row: &core::Row) -> Option<String> {
    let todo = row.kind == "todo" || c.row.kind == "todo";
    if !slot(row, c.row) || !todo {
        return None;
    }
    if c.evidence.branch != Rel::Same {
        return Some("another branch".into());
    }
    match (c.row.to_who(), row.to_who()) {
        (Some(old), Some(new)) if !old.eq_ignore_ascii_case(new) => {
            Some(format!("addressed to {old}"))
        }
        _ => None,
    }
}
