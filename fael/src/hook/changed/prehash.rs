//! A pull reads thousands of stamped files to say which rows are dormant; reading
//! them on several threads is the same answer sooner. No cache across runs: every
//! call reads the disk as it is now.

use super::{Blobs, resolve};
use crate::core;
use std::collections::HashSet;
use std::path::Path;

/// Below this many files a thread costs more than it saves.
const PER_THREAD: usize = 64;
/// More readers than this only queue on the disk.
const MAX_THREADS: usize = 8;

/// The cheap half of `dormant`: only a row of this kind, with stamps, can go dormant.
pub(super) fn may_sleep(r: &core::Row) -> bool {
    !core::is_work(&r.kind) && !core::is_handoff(r) && r.held().is_none()
}

/// The `Blobs` for every file `dormant` may ask about for `rows`. A file it
/// would have skipped (an earlier one settled the row) is read too.
pub(super) fn prehash(rows: &[&core::Row], root: &Path, al: &core::Aliases, cap: u64) -> Blobs {
    let targets: HashSet<String> = rows
        .iter()
        .filter(|r| may_sleep(r))
        .filter_map(|r| r.file_hashes())
        .flat_map(|fh| fh.iter())
        .filter(|(_, v)| v.is_string())
        .filter_map(|(f, _)| resolve(al, root, f))
        .collect();
    let targets: Vec<String> = targets.into_iter().collect();
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_THREADS)
        .min(targets.len() / PER_THREAD);
    // too few to share out: `dormant` reads them as it goes
    if threads < 2 {
        return Blobs::new();
    }
    let read = |part: &[String]| {
        part.iter()
            .map(|t| (t.clone(), super::blob_at(root, t, cap)))
            .collect::<Vec<_>>()
    };
    std::thread::scope(|s| {
        let readers: Vec<_> = targets
            .chunks(targets.len().div_ceil(threads))
            .map(|part| s.spawn(move || read(part)))
            .collect();
        readers
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read ahead on threads or on demand, a file gets the same answer: enough
    /// files to start threads, one changed, one gone, one over the cap.
    #[test]
    fn prehash_holds_what_the_lazy_read_would() {
        let d = std::env::temp_dir().join(format!("fael-prehash-{}", core::ulid()));
        std::fs::create_dir_all(&d).unwrap();
        let names: Vec<String> = (0..4 * PER_THREAD).map(|i| format!("f{i}")).collect();
        for n in &names {
            std::fs::write(d.join(n), n).unwrap();
        }
        std::fs::remove_file(d.join("f1")).unwrap();
        std::fs::write(d.join("f2"), "x".repeat(100)).unwrap();
        let fh: serde_json::Map<String, serde_json::Value> =
            names.iter().map(|n| (n.clone(), "0".into())).collect();
        let row: core::Row = serde_json::from_value(serde_json::json!({
            "id": "a", "ts": "2026-01-01T00:00:00Z", "kind": "decision", "by": "t",
            "text": "t", "files": names, "fh": fh,
        }))
        .unwrap();
        let read = prehash(&[&row], &d, &core::Aliases::default(), 50);
        if std::thread::available_parallelism().is_ok_and(|n| n.get() > 1) {
            assert_eq!(read.len(), names.len());
        }
        for (name, blob) in &read {
            assert_eq!(blob, &super::super::blob_at(&d, name, 50), "{name}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
