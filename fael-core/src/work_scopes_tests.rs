use super::*;
use crate::chunks_file::{ChunkEntry, ChunksFile, chunks_path};
use crate::work_file::{WorkFile, work_path};

fn dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("fael-scopes-{}", crate::ulid()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn chunk(uid: &str, label: Option<&str>, scope: &[&str], state: &str) -> ChunkEntry {
    ChunkEntry {
        uid: uid.into(),
        label: label.map(String::from),
        plan: "p".into(),
        scope: scope.iter().map(|s| s.to_string()).collect(),
        state: state.into(),
        ..ChunkEntry::default()
    }
}

fn run(chunk: &str, worktree: &str, session: Option<&str>) -> WorkRun {
    WorkRun {
        run: format!("R-{chunk}"),
        chunk: chunk.into(),
        title: String::new(),
        scope: vec![],
        branch: None,
        base: None,
        worktree: Some(worktree.into()),
        session: session.map(String::from),
        client: None,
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

fn write(d: &Path, mut chunks: Vec<ChunkEntry>, runs: Vec<WorkRun>) {
    for (i, c) in chunks.iter_mut().enumerate() {
        c.seq = i as i64 + 1;
    }
    let cf = ChunksFile {
        v: 1,
        chunks,
        updated: String::new(),
    };
    std::fs::write(chunks_path(d), serde_json::to_vec(&cf).unwrap()).unwrap();
    let wf = WorkFile {
        v: 1,
        runs,
        updated: String::new(),
    };
    std::fs::write(work_path(d), serde_json::to_vec(&wf).unwrap()).unwrap();
}

fn other(uid: &str, scope: &[&str]) -> Other {
    Other {
        uid: uid.into(),
        name: format!("p/{uid}"),
        state: "running".into(),
        scope: scope.iter().map(|s| s.to_string()).collect(),
        branch: None,
        client: None,
        doing: None,
        since: None,
        last_seen: None,
        touched: Vec::new(),
    }
}

#[test]
fn reads_held_scope_and_other_unfinished_scopes() {
    let d = dir();
    let mut u1 = chunk("U1", Some("a"), &["src/a/"], "running");
    u1.pair = vec!["U5".into()];
    write(
        &d,
        vec![
            u1,
            chunk("U2", Some("b"), &["src/b/", "shared/x"], "ready"),
            chunk("U3", Some("c"), &["src/c/"], "done"),
            chunk("U4", None, &["src/d/"], "ready"),
            chunk("U5", Some("e"), &["src/e/"], "review"),
        ],
        vec![run("U1", "/wt", Some("S"))],
    );
    let s = scopes(&d, "/wt", "", &["shared/".into()]).unwrap();
    assert_eq!((s.uid.as_str(), s.declared.len()), ("U1", 2));
    let names: Vec<&str> = s.others.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(
        names,
        ["p/b", "p/U4"],
        "done, own and pair partner left out"
    );
    assert_eq!(s.others[0].scope, ["src/b/"], "shared path dropped");
    assert_eq!(s.others[0].state, "ready", "state as stored");
    assert!(
        s.others.iter().all(|o| o.touched.is_empty()),
        "none touched"
    );
    assert!(scopes(&d, "/other", "", &[]).is_none());
    assert!(scopes(&d, "/other", "T", &[]).is_none(), "another session");
    assert_eq!(
        scopes(&d, "/other", "S", &[]).map(|s| s.uid),
        Some("U1".into()),
        "same session, other worktree"
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn reads_a_live_partner_touch_with_branch_doing_and_since() {
    let d = dir();
    let mut mine = run("U1", "/w1", Some("S1"));
    mine.touched = vec!["src/a/x.rs".into()];
    let mut theirs = run("U2", "/w2", Some("S2"));
    theirs.branch = Some("feat-x".into());
    theirs.client = Some("claude".into());
    theirs.doing = Some("wiring auth".into());
    theirs.touched = vec!["src/a/x.rs".into()];
    theirs.started = "2026-10-11T09:05:00Z".into();
    theirs.last_seen = Some("2026-10-11T09:06:00Z".into());
    write(
        &d,
        vec![
            chunk("U1", Some("a"), &["src/a/"], "running"),
            chunk("U2", Some("b"), &["src/b/"], "running"),
        ],
        vec![mine, theirs],
    );
    let s = scopes(&d, "/w1", "", &[]).unwrap();
    assert_eq!(s.others.len(), 1);
    let o = &s.others[0];
    assert_eq!(o.touched, ["src/a/x.rs"]);
    assert_eq!(o.branch.as_deref(), Some("feat-x"));
    assert_eq!(o.client.as_deref(), Some("claude"));
    assert_eq!(o.doing.as_deref(), Some("wiring auth"));
    assert_eq!(o.since.as_deref(), Some("2026-10-11T09:05:00Z"));
    assert_eq!(o.last_seen.as_deref(), Some("2026-10-11T09:06:00Z"));
    assert_eq!(
        s.touched_overlap("src/a/x.rs", &[]).map(|o| o.uid.as_str()),
        Some("U2"),
        "touched fires inside my scope"
    );
    let s = scopes(&d, "/w1", "", &["src/a/".into()]).unwrap();
    assert_eq!(s.others[0].touched, Vec::<String>::new());
    assert!(
        s.touched_overlap("src/a/x.rs", &["src/a/".into()])
            .is_none()
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn without_an_index_live_runs_still_overlap_by_their_own_scope() {
    let d = dir();
    let mut mine = run("U1", "/w1", None);
    mine.scope = vec!["src/a/".into()];
    let mut theirs = run("U2", "/w2", None);
    theirs.scope = vec!["src/b/".into()];
    let wf = WorkFile {
        v: 1,
        runs: vec![mine, theirs],
        updated: String::new(),
    };
    std::fs::write(work_path(&d), serde_json::to_vec(&wf).unwrap()).unwrap();
    let s = scopes(&d, "/w1", "", &[]).unwrap();
    assert_eq!(s.declared, ["src/a/"]);
    assert_eq!(
        s.scope_overlap("src/b/x.rs", &[]).map(|o| o.uid.as_str()),
        Some("U2")
    );
    assert!(s.scope_overlap("src/a/x.rs", &[]).is_none(), "in scope");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn overlap_names_only_an_open_owner_outside_my_scope() {
    let s = Scopes {
        uid: "U1".into(),
        declared: vec!["src/a/".into()],
        others: vec![Other {
            uid: "U2".into(),
            name: "p/b".into(),
            state: "open".into(),
            scope: vec!["src/b/".into()],
            branch: None,
            client: None,
            doing: None,
            since: None,
            last_seen: None,
            touched: Vec::new(),
        }],
    };
    assert_eq!(
        s.overlap("src/b/x.rs", &[]).map(|o| o.uid.as_str()),
        Some("U2")
    );
    assert_eq!(
        s.scope_overlap("src/b/x.rs", &[]).map(|o| o.uid.as_str()),
        Some("U2")
    );
    assert!(
        s.touched_overlap("src/b/x.rs", &[]).is_none(),
        "none touched"
    );
    assert!(s.overlap("src/a/x.rs", &[]).is_none(), "in scope");
    assert!(s.overlap("src/z.rs", &[]).is_none(), "unowned");
    assert!(
        s.overlap("src/b/x.rs", &["src/b/".into()]).is_none(),
        "shared"
    );
    let none = Scopes {
        declared: vec![],
        ..s
    };
    assert!(
        none.overlap("src/b/x.rs", &[]).is_none(),
        "no declared scope"
    );
}

#[test]
fn touched_overlap_fires_inside_my_scope_and_wins() {
    let mut o = other("U2", &["src/b/"]);
    o.branch = Some("feat-x".into());
    o.doing = Some("wiring auth".into());
    o.since = Some("2026-10-11T09:05:00Z".into());
    o.touched = vec!["src/a/x.rs".into()];
    let s = Scopes {
        uid: "U1".into(),
        declared: vec!["src/a/".into()],
        others: vec![o],
    };
    assert_eq!(
        s.touched_overlap("src/a/x.rs", &[]).map(|o| o.uid.as_str()),
        Some("U2"),
        "inside my scope still names the toucher"
    );
    assert_eq!(
        s.overlap("src/a/x.rs", &[]).map(|o| o.uid.as_str()),
        Some("U2"),
        "touched wins over in-scope silence"
    );
    assert!(s.scope_overlap("src/a/x.rs", &[]).is_none(), "in scope");
    assert!(s.touched_overlap("src/a/other.rs", &[]).is_none());
    assert!(
        s.touched_overlap("src/a/x.rs", &["src/a/".into()])
            .is_none(),
        "shared"
    );
    assert!(
        s.touched_overlap("docs/a/x.rs", &[]).is_none(),
        "docs is nobody's"
    );
    let none = Scopes {
        uid: "U1".into(),
        declared: vec![],
        others: vec![other("U2", &["src/b/"])],
    };
    assert!(
        none.touched_overlap("src/a/x.rs", &[]).is_none(),
        "no declared scope"
    );
}
