//! `[Owner dormant]`: open `from: user` decisions whose every stamped file changed
//! since they were written and that nobody judged — dormant (key product:row-lifecycle), so
//! only one line at an edit of their file (`hook::owner_call`) shows them, never kickoff or
//! plain `find`. The user's call is the user's to retire, so doctor hands the list back
//! with each verdict ready for the agent to ask the user. In vela 207 and in colony 120
//! such decisions sat hidden (2026-12-09). A fact from the stamps, never a verdict:
//! fael closes nothing here, and `--fix` never touches it.

use crate::core;

/// The `[Owner dormant]` note, oldest first.
pub(super) fn problem(r: &crate::Repo, log: &core::Log) -> Option<core::Problem> {
    let mut marked = log.clone();
    crate::hook::mark_dormant_files(r, &mut marked);
    let mut hits: Vec<&core::Row> = core::find(log, &core::Filter::default())
        .into_iter()
        .filter(|w| w.kind == "decision" && w.from_user() && marked.dormant.contains(&w.id))
        .collect();
    hits.sort_by(|a, b| a.id.cmp(&b.id));
    if hits.is_empty() {
        return None;
    }
    let ab = core::abbrev(log);
    let (eg, more) = core::split_shown(
        hits.iter()
            .map(|w| {
                let t = w
                    .title
                    .as_deref()
                    .map(|t| format!(" \"{t}\""))
                    .unwrap_or_default();
                format!("{}{t}", ab.short(&w.id))
            })
            .collect(),
    );
    Some(
        core::Problem::info(
            core::ProblemKind::OwnerDormant,
            format!(
                "{} decision(s) the user made have every file changed since and nobody judged \
                 them — said only at an edit of their file, as changed since; ask the user for each: still holds → \
                 `fael bump <id> --why \"user: still holds\"` · done → `fael close <id> \"user: \
                 <why>\"` · changed → re-file with `--from user --supersedes <id>` (e.g. {})",
                hits.len(),
                eg.join("; ")
            ),
        )
        .with_ids(hits.iter().map(|w| w.id.clone()).collect())
        .with_more(more),
    )
}
