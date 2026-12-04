//! `fael close` sees the chunks that link an issue (issue 01M5AQ2T follow-up).
//! Read off the fael-owned `chunks.json` — fail-open, so core never depends on crew.

/// Open chunks still linked to `id` whose every other linked issue is closed: one
/// warning per chunk, never a reject — the close already landed elsewhere is not this
/// close's fault to refuse. Each line names the drop that finishes the job. A chunk
/// with another issue open has work left and stays silent, as `chunk start` lets it run.
pub(crate) fn lines(r: &crate::Repo, log: &crate::core::Log, id: &str) -> Vec<String> {
    let dir = r.work_dir();
    let shut = crate::core::closed(log);
    crate::core::chunks_file::linked_open(dir, id)
        .into_iter()
        .filter(|(uid, _)| {
            crate::core::chunks_file::issues(dir, uid)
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
