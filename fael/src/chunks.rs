//! `fael close` sees the chunks that link an issue (issue 01M5AQ2T follow-up).
//! Read-only through `core::work` — fail-open, so core never depends on crew.

/// Open chunks still linked to `id` whose every other linked issue is closed: one
/// warning per chunk, never a reject — the close already landed elsewhere is not this
/// close's fault to refuse. Each line names the drop that finishes the job. A chunk
/// with another issue open has work left and stays silent, as `chunk start` lets it run.
pub(crate) fn lines(r: &crate::Repo, log: &crate::core::Log, id: &str) -> Vec<String> {
    let db = crate::core::work::db_for(r.journal.as_deref(), &r.fael);
    let shut = crate::core::closed(log);
    crate::core::work::linked_open_chunks(&db, id)
        .into_iter()
        .filter(|(uid, _)| {
            crate::core::work::chunk_issues(&db, uid)
                .iter()
                .all(|i| i == id || shut.contains(i.as_str()))
        })
        .map(|(uid, state)| {
            format!(
                "warning: chunk {uid} ({state}) still links {id} — done elsewhere? fael chunk drop {uid} …"
            )
        })
        .collect()
}
