use super::*;
use crate::work_file::{WorkDrift, WorkFile, WorkNote, work_path};

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("fael-workread-{}", crate::ulid()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(chunk: &str, worktree: Option<&str>, session: Option<&str>) -> WorkRun {
    WorkRun {
        run: format!("R-{chunk}"),
        chunk: chunk.into(),
        title: "t".into(),
        scope: vec![],
        branch: None,
        base: None,
        worktree: worktree.map(String::from),
        session: session.map(String::from),
        client: Some("claude".into()),
        model: None,
        cost: None,
        last_seen: None,
        touched: vec![],
        doing: None,
        started: "2026-10-11T09:00:00Z".into(),
        drift: None,
        notes: vec![],
    }
}

fn note(id: &str, text: &str, worktree: Option<&str>) -> WorkNote {
    WorkNote {
        id: id.into(),
        text: text.into(),
        session: Some("W".into()),
        worktree: worktree.map(String::from),
        at: None,
    }
}

fn write(d: &Path, runs: Vec<WorkRun>) {
    let wf = WorkFile {
        v: 1,
        runs,
        updated: String::new(),
    };
    std::fs::write(work_path(d), serde_json::to_vec(&wf).unwrap()).unwrap();
}

#[test]
fn absent_files_read_empty() {
    let d = dir();
    assert!(held(&d, "/a", "S").is_empty());
    assert_eq!(last_note(&d, "/a", "S"), None);
    assert_eq!(inbox(&d, "/a", "S"), None);
    assert_eq!(drift(&d, "/a", "S"), None);
    assert!(history(&d).is_empty());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_run_is_found_by_worktree_or_by_its_session() {
    let d = dir();
    write(&d, vec![run("U", Some("/a"), Some("S"))]);
    assert_eq!(held(&d, "/a", "").len(), 1, "worktree");
    assert_eq!(held(&d, "/b", "S").len(), 1, "same session");
    assert!(held(&d, "/b", "T").is_empty(), "another session");
    assert!(
        held(&d, "/b", "").is_empty(),
        "empty session: worktree only"
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn last_note_is_the_newest_and_inbox_drops_own_worktree_notes() {
    let d = dir();
    let mut r = run("U", Some("/a"), None);
    r.notes = vec![
        note("3", "from elsewhere", Some("/b")),
        note("4", "", None),
        note("5", "my checkpoint", Some("/a")),
    ];
    write(&d, vec![r]);
    let (uid, n) = last_note(&d, "/a", "").unwrap();
    let n = n.unwrap();
    assert_eq!((uid.as_str(), n.id.as_str()), ("U", "5"));
    assert_eq!(n.client, "claude");
    let (_, notes) = inbox(&d, "/a", "").unwrap();
    let ids: Vec<&str> = notes.iter().map(|n| n.0.as_str()).collect();
    assert_eq!(ids, ["3"], "own worktree and empty notes left out");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn drift_renders_the_recorded_fields() {
    let d = dir();
    let mut r = run("U", Some("/a"), None);
    r.drift = Some(WorkDrift {
        event: "9".into(),
        fields: vec!["brief".into(), "scope".into()],
    });
    write(&d, vec![r]);
    let got = drift(&d, "/a", "").unwrap();
    assert_eq!(got.event, "9");
    assert!(got.text().contains("(brief, scope)"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn history_skips_a_bad_line() {
    let d = dir();
    std::fs::write(
        runs_path(&d),
        "{\"v\":1,\"run\":\"R\",\"chunk\":\"U\",\"plan\":\"p\",\"ended\":\"2026-10-12T00:00:00Z\"}\n{nope\n",
    )
    .unwrap();
    let h = history(&d);
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].plan.as_deref(), Some("p"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn another_session_in_the_worktree_never_stamps_a_bound_run() {
    let r = run("U", Some("/a"), Some("S"));
    assert!(stamps(&r, "/a", "S"), "own session");
    assert!(stamps(&r, "/b", "S"), "own session, other cwd");
    assert!(!stamps(&r, "/a", "T"), "another session here");
    assert!(stamps(&run("U", Some("/a"), None), "/a", "T"), "unbound");
}

#[test]
fn a_re_appended_history_row_wins_in_place() {
    let d = dir();
    std::fs::write(
        runs_path(&d),
        "{\"run\":\"R\",\"chunk\":\"A\"}\n{\"run\":\"R\",\"chunk\":\"B\"}\n{\"run\":\"R\",\"chunk\":\"A\",\"cost\":2.5}\n",
    )
    .unwrap();
    let h = history(&d);
    let got: Vec<(&str, Option<f64>)> = h.iter().map(|x| (x.chunk.as_str(), x.cost)).collect();
    assert_eq!(got, [("A", Some(2.5)), ("B", None)], "pair rows kept apart");
    let _ = std::fs::remove_dir_all(d);
}
