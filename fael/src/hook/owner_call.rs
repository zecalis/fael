//! The user's own call outlives file churn (key product:row-lifecycle). A decision goes
//! dormant once every stamped file changed, and the work that carries the decision out
//! is what changes them: in vela and colony half of the user's dormant decisions had
//! lapsed within 13 and 1.5 hours (2026-12-27). An agent's dormant row stays silent; a
//! `from: user` one is said at an edit of its file, marked as changed since: one a push,
//! `PER_SESSION` a session, each once. It asks for no bump, since the next commit would
//! make the row dormant again. fael says the files changed, never whether the call holds.

use super::changed::own_row;
use super::say::{Kind, Line, Outbox};
use crate::core;

/// The most owner calls one session is told.
const PER_SESSION: usize = 5;
const MARK: &str = "~owner:";

/// The seen-list line that counts an owner call toward `PER_SESSION`.
pub(super) fn mark(id: &str) -> String {
    format!("{MARK}{id}")
}

/// The dormant `from: user` decisions on the edited files themselves (tier 0), without
/// those this session filed.
pub(super) fn lapsed<'a>(
    tiered: &[(&'a core::Row, usize)],
    session: &str,
    mut dormant: impl FnMut(&core::Row) -> bool,
) -> Vec<(&'a core::Row, usize)> {
    tiered
        .iter()
        .filter(|(r, tier)| {
            *tier == 0
                && r.kind == "decision"
                && r.from_user()
                && !own_row(r, session)
                && dormant(r)
        })
        .copied()
        .collect()
}

/// The newest of `lapsed` this session was not told yet, `None` past the session's cap.
pub(super) fn line(log: &core::Log, lapsed: &[(&core::Row, usize)], out: &Outbox) -> Option<Line> {
    if out.lines.iter().filter(|l| l.starts_with(MARK)).count() >= PER_SESSION {
        return None;
    }
    let (r, tier) = lapsed
        .iter()
        .filter(|(r, _)| !super::push::was_told(out, r))
        .max_by(|a, b| a.0.id.cmp(&b.0.id))?;
    Some(Line {
        kind: Kind::OwnerCall { id: r.id.clone() },
        text: format!(
            "fael: the user decided this, its files changed since:\n{} — code disagrees? ask the user before you change either\n",
            core::push_line(log, r, *tier).trim_end()
        ),
    })
}
