use super::*;

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("fael-chunks-{}", crate::ulid()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn chunk(uid: &str, seq: i64, state: &str) -> ChunkEntry {
    ChunkEntry {
        uid: uid.into(),
        seq,
        plan: "p".into(),
        plan_title: "Plan P".into(),
        title: format!("title {uid}"),
        brief: Some(format!("brief of {uid}\nmore")),
        state: state.into(),
        ..ChunkEntry::default()
    }
}

fn write(d: &Path, chunks: Vec<ChunkEntry>) {
    let cf = ChunksFile {
        v: 1,
        chunks,
        updated: String::new(),
    };
    std::fs::write(chunks_path(d), serde_json::to_vec(&cf).unwrap()).unwrap();
}

#[test]
fn absent_or_broken_reads_as_no_chunks() {
    let d = dir();
    assert!(!is_chunk(&d, "01M5AF5W"));
    assert!(brief(&d, "01M5AF5WHVBRJ9629ZYA2HF9XY").is_none());
    assert!(linked_open(&d, "X").is_empty());
    assert!(kickoff_text(&d, "p", "/w", "2026-10-19").is_none());
    std::fs::write(chunks_path(&d), "{nope").unwrap();
    assert!(read(&d).chunks.is_empty());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn is_chunk_and_brief_by_uid_label_or_unique_prefix() {
    let d = dir();
    let mut a = chunk("01M5AAAA1111", 1, "open");
    a.label = Some("seam".into());
    write(&d, vec![a, chunk("01M5AAAB2222", 2, "done")]);
    assert!(is_chunk(&d, "01m5aaab"), "prefix, any case");
    assert!(!is_chunk(&d, "01M6"));
    assert_eq!(brief(&d, "seam").unwrap().uid, "01M5AAAA1111");
    assert_eq!(brief(&d, "01M5AAAB").unwrap().uid, "01M5AAAB2222");
    assert!(brief(&d, "01M5AAA").is_none(), "short prefix");
    assert!(brief(&d, "01M5AAAA").is_some());
    let b = brief(&d, "01M5AAAA1111").unwrap();
    assert_eq!((b.plan.as_str(), b.plan_title.as_str()), ("p", "Plan P"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn linked_open_skips_finished_chunks() {
    let d = dir();
    let mut a = chunk("A", 1, "open");
    a.issues = vec!["I1".into()];
    let mut b = chunk("B", 2, "done");
    b.issues = vec!["I1".into()];
    write(&d, vec![a, b]);
    assert_eq!(
        linked_open(&d, "I1"),
        [("A".to_string(), "open".to_string())]
    );
    assert_eq!(issues(&d, "B"), ["I1"]);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn kickoff_offers_the_first_ready_chunk_in_plan_order() {
    let d = dir();
    let mut b = chunk("B", 2, "open");
    b.after = vec!["A".into()];
    let mut c = chunk("C", 3, "waiting");
    c.wait_on = Some("data".into());
    c.wait_until = Some("2026-10-01".into());
    write(&d, vec![chunk("A", 1, "running"), b, c]);
    let t = kickoff_text(&d, "p", "/w", "2026-10-19").unwrap();
    assert!(
        t.starts_with("next chunk: C — title C\n> brief of C\n"),
        "{t}"
    );
    let t = kickoff_text(&d, "p", "/w", "2026-09-01").unwrap();
    assert!(t.starts_with("no chunk of p is ready"), "{t}");
    assert!(kickoff_text(&d, "other", "/w", "2026-10-19").is_none());
    let _ = std::fs::remove_dir_all(d);
}
