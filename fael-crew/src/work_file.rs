//! crew's writer for the fael-owned work context (§5a) + run history (§5b).
//! Own v1 copy, no fael_core import (crate-cut); verbs sync after commit, best-effort and idempotent.

use super::store::Store;
use rusqlite::Connection;
use std::path::{Path, PathBuf};

fn work_path(dir: &Path) -> PathBuf {
    dir.join("work.json")
}

fn runs_path(dir: &Path) -> PathBuf {
    dir.join("runs.jsonl")
}

// Own v1 copy (shape §5a/5b); missing fields default, never an error.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct WorkRun {
    run: String,
    chunk: String,
    title: String,
    scope: Vec<String>,
    branch: Option<String>,
    base: Option<String>,
    worktree: Option<String>,
    session: Option<String>,
    client: Option<String>,
    model: Option<String>,
    cost: Option<f64>,
    last_seen: Option<String>,
    touched: Vec<String>,
    doing: Option<String>,
    started: String,
    drift: Option<WorkDrift>,
    notes: Vec<WorkNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct WorkDrift {
    event: String,
    fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct WorkNote {
    id: String,
    text: String,
    session: Option<String>,
    worktree: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct WorkFile {
    #[serde(default = "one")]
    v: u8,
    runs: Vec<WorkRun>,
    updated: String,
}

fn one() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct HistoryRun {
    #[serde(default = "one")]
    v: u8,
    run: String,
    chunk: String,
    session: Option<String>,
    started: String,
    ended: String,
    pr: Option<i64>,
    branch: Option<String>,
    base: Option<String>,
    after_handoff: bool,
    done: bool,
    client: Option<String>,
    model: Option<String>,
    cost: Option<f64>,
}

fn read(dir: &Path) -> WorkFile {
    let Ok(text) = std::fs::read_to_string(work_path(dir)) else {
        return WorkFile {
            v: 1,
            ..Default::default()
        };
    };
    serde_json::from_str(&text).unwrap_or(WorkFile {
        v: 1,
        ..Default::default()
    })
}

fn tmp_name(dir: &Path) -> PathBuf {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    dir.join(format!(".fael-tmp-{}-{ns}-{n}", std::process::id()))
}

fn write_locked(dir: &Path, wf: &WorkFile) -> bool {
    let Ok(guard) = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("work.json.lock"))
    else {
        return false;
    };
    let _exclusive = guard.lock().is_ok();
    let Ok(bytes) = serde_json::to_vec_pretty(wf) else {
        return false;
    };
    let tmp = tmp_name(dir);
    if std::fs::write(&tmp, bytes).is_err() {
        return false;
    }
    std::fs::rename(&tmp, work_path(dir)).is_ok()
}

/// Insert or replace `run`, keeping notes/drift the file already holds.
fn upsert(dir: &Path, run: WorkRun) {
    let mut wf = read(dir);
    match wf.runs.iter_mut().find(|r| r.run == run.run) {
        Some(e) => {
            let (notes, drift) = (e.notes.clone(), e.drift.clone());
            *e = run;
            e.notes = notes;
            e.drift = drift;
        }
        None => wf.runs.push(run),
    }
    wf.v = 1;
    let _ = write_locked(dir, &wf);
}

fn lines(s: Option<String>) -> Vec<String> {
    s.unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// One live db row as a file row (cols 0-14 of the run+chunk join below).
fn work_run(r: &rusqlite::Row) -> rusqlite::Result<WorkRun> {
    Ok(WorkRun {
        run: r.get(0)?,
        chunk: r.get(1)?,
        title: r.get(2).unwrap_or_default(),
        scope: lines(r.get(3)?),
        branch: r.get(4)?,
        base: r.get(5).unwrap_or(None),
        worktree: r.get(6)?,
        session: r.get(7)?,
        client: r.get(8)?,
        model: r.get(9)?,
        cost: r.get(10)?,
        last_seen: r.get(11)?,
        touched: lines(r.get(12)?),
        doing: r.get(13)?,
        started: r.get(14).unwrap_or_default(),
        ..Default::default()
    })
}

const RUN_COLS: &str = "r.start, c.uid, c.title, c.scope, r.branch, r.base, r.worktree, r.session, r.client, r.model, r.cost, r.last_seen, r.touched, r.touch_msg, r.started";

/// Live db rows for `cond` as file rows (drift/notes stay as the file holds them).
fn collect_live(conn: &Connection, cond: &str, args: &[&dyn rusqlite::ToSql]) -> Vec<WorkRun> {
    let sql = format!(
        "SELECT {RUN_COLS} FROM run r JOIN chunk c ON c.id = r.chunk WHERE {cond} ORDER BY r.id"
    );
    let mut q = match conn.prepare(&sql) {
        Ok(q) => q,
        Err(_) => return vec![],
    };
    q.query_map(args, work_run)
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .unwrap_or_default()
}

/// One run the db holds ended, with its chunk key for the history predicates.
struct EndedRow {
    run: WorkRun,
    ended: String,
    pr: Option<i64>,
    chunk_id: i64,
}

fn ended_where(conn: &Connection, cond: &str, args: &[&dyn rusqlite::ToSql]) -> Vec<EndedRow> {
    let sql = format!(
        "SELECT {RUN_COLS}, r.ended, r.pr, c.id FROM run r JOIN chunk c ON c.id = r.chunk WHERE {cond} ORDER BY r.id"
    );
    let mut q = match conn.prepare(&sql) {
        Ok(q) => q,
        Err(_) => return vec![],
    };
    q.query_map(args, |r| {
        Ok(EndedRow {
            run: work_run(r)?,
            ended: r.get(15)?,
            pr: r.get(16)?,
            chunk_id: r.get(17)?,
        })
    })
    .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
    .unwrap_or_default()
}

fn ended_at(conn: &Connection, now: &str) -> Vec<EndedRow> {
    ended_where(conn, "r.ended = ?1", &[&now])
}

fn ended_one(conn: &Connection, id: &str) -> Option<EndedRow> {
    ended_where(conn, "r.start = ?1 AND r.ended IS NOT NULL", &[&id]).pop()
}

/// `after_handoff`: the chunk is after one whose agent done/review word predates the run.
fn after_handoff(conn: &Connection, chunk: i64, started: &str) -> bool {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM edge g JOIN chunk d ON d.id = g.dst JOIN event e ON e.chunk_uid = d.uid WHERE g.src = ?1 AND g.kind = 'after' AND e.by = 'agent' AND e.to_state IN ('done', 'review') AND COALESCE(e.text, '') != '' AND julianday(e.at) < julianday(?2))", rusqlite::params![chunk, started], |r| r.get(0)).unwrap_or(false)
}

/// `done`: an agent done/review event fell inside the run's span.
fn run_done(conn: &Connection, uid: &str, started: &str, ended: &str) -> bool {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM event e WHERE e.chunk_uid = ?1 AND e.by = 'agent' AND e.to_state IN ('done', 'review') AND julianday(e.at) >= julianday(?2) AND julianday(e.at) <= julianday(?3))", rusqlite::params![uid, started, ended], |r| r.get(0)).unwrap_or(false)
}

/// Runs the db holds ended: drop them from the file, append one history line
/// each (already-recorded runs are dropped without re-appending).
fn record_ends(conn: &Connection, dir: &Path, now: &str) {
    let mut ended = ended_at(conn, now);
    // Reconcile: a file run the db holds ended never stays listed — heals a
    // crash between the file write and the history append, or a missed site.
    let mut seen: std::collections::BTreeSet<String> =
        ended.iter().map(|e| e.run.run.clone()).collect();
    for id in read(dir).runs.iter().map(|r| r.run.clone()) {
        if seen.contains(&id) {
            continue;
        }
        if let Some(e) = ended_one(conn, &id) {
            seen.insert(id);
            ended.push(e);
        }
    }
    if ended.is_empty() {
        return;
    }
    let known: std::collections::BTreeSet<String> = std::fs::read_to_string(runs_path(dir))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| v.get("run").and_then(|r| r.as_str()).map(String::from))
        .collect();
    let mut fresh: Vec<String> = vec![];
    for e in &ended {
        if known.contains(&e.run.run) {
            continue;
        }
        let h = HistoryRun {
            v: 1,
            run: e.run.run.clone(),
            chunk: e.run.chunk.clone(),
            session: e.run.session.clone(),
            started: e.run.started.clone(),
            ended: e.ended.clone(),
            pr: e.pr,
            branch: e.run.branch.clone(),
            base: e.run.base.clone(),
            after_handoff: after_handoff(conn, e.chunk_id, &e.run.started),
            done: run_done(conn, &e.run.chunk, &e.run.started, &e.ended),
            client: e.run.client.clone(),
            model: e.run.model.clone(),
            cost: e.run.cost,
        };
        if let Ok(line) = serde_json::to_string(&h) {
            fresh.push(line);
        }
    }
    let gone: std::collections::BTreeSet<&str> = ended.iter().map(|e| e.run.run.as_str()).collect();
    let mut wf = read(dir);
    wf.runs.retain(|r| !gone.contains(r.run.as_str()));
    wf.v = 1;
    if write_locked(dir, &wf) && !fresh.is_empty() {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(runs_path(dir))
        {
            for line in &fresh {
                let _ = writeln!(f, "{line}");
            }
        }
    }
}

impl Store {
    /// The contract dir: the journal holding this store's db. `None` in memory.
    fn wf_dir(&self) -> Option<PathBuf> {
        self.dir.clone()
    }

    /// After a start commit: bind run R's live rows, record runs this start ended.
    pub fn sync_start(&self, run: &str, now: &str) {
        let Some(dir) = self.wf_dir() else { return };
        for r in collect_live(&self.conn, "r.start = ?1 AND r.ended IS NULL", &[&run]) {
            upsert(&dir, r);
        }
        record_ends(&self.conn, &dir, now);
    }

    /// After a commit that may have ended runs: drop them, append history.
    pub fn sync_ends(&self, now: &str) {
        let Some(dir) = self.wf_dir() else { return };
        record_ends(&self.conn, &dir, now);
    }

    /// After a touch commit: refresh touched/doing on the chunk's live runs.
    pub fn sync_touch(&self, uid: &str) {
        let Some(dir) = self.wf_dir() else { return };
        for r in collect_live(&self.conn, "c.uid = ?1 AND r.ended IS NULL", &[&uid]) {
            let mut wf = read(&dir);
            match wf.runs.iter_mut().find(|e| e.run == r.run) {
                Some(e) => {
                    e.touched = r.touched.clone();
                    e.doing = r.doing.clone();
                }
                None => wf.runs.push(r),
            }
            wf.v = 1;
            let _ = write_locked(&dir, &wf);
        }
    }

    /// After a note commit: append it to the chunk's live runs, if the file has any.
    pub fn sync_note(&self, uid: &str, text: &str, session: Option<&str>, worktree: Option<&str>) {
        let eid: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM event WHERE chunk_uid = ?1 AND text = ?2 ORDER BY id DESC LIMIT 1",
                rusqlite::params![uid, text],
                |r| r.get(0),
            )
            .ok();
        let Some(eid) = eid else { return };
        let note = WorkNote {
            id: eid.to_string(),
            text: text.to_string(),
            session: session.filter(|s| !s.is_empty()).map(String::from),
            worktree: worktree.filter(|w| !w.is_empty()).map(String::from),
        };
        let Some(dir) = self.wf_dir() else { return };
        let mut wf = read(&dir);
        let mut hit = false;
        for e in wf.runs.iter_mut().filter(|r| r.chunk == uid) {
            if e.notes.iter().any(|n| n.id == note.id) {
                continue;
            }
            e.notes.push(note.clone());
            hit = true;
        }
        if !hit {
            return;
        }
        wf.v = 1;
        let _ = write_locked(&dir, &wf);
    }

    /// After an edit commit: refresh the live runs' drift (cleared when none).
    pub fn sync_drift(&self, uid: &str) {
        let drift = self.drift(uid).map(|d| WorkDrift {
            event: d.event.to_string(),
            fields: d.fields,
        });
        let Some(dir) = self.wf_dir() else { return };
        let mut wf = read(&dir);
        let mut hit = false;
        for e in wf.runs.iter_mut().filter(|r| r.chunk == uid) {
            e.drift = drift.clone();
            hit = true;
        }
        if !hit {
            return;
        }
        wf.v = 1;
        let _ = write_locked(&dir, &wf);
    }
}
