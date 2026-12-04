//! crew's writer for the fael-owned work context (§5a) + run history (§5b).
//! Own v1 copy, no fael_core import (crate-cut); verbs sync after commit, best-effort and idempotent.

use super::store::Store;
use rusqlite::Connection;
use std::path::{Path, PathBuf};

pub(super) fn work_path(dir: &Path) -> PathBuf {
    dir.join("work.json")
}

pub(super) fn runs_path(dir: &Path) -> PathBuf {
    dir.join("runs.jsonl")
}

// Own v1 copy (shape §5a/5b); missing fields default, never an error.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub(super) struct WorkRun {
    pub(super) run: String,
    pub(super) chunk: String,
    pub(super) title: String,
    pub(super) scope: Vec<String>,
    pub(super) branch: Option<String>,
    pub(super) base: Option<String>,
    pub(super) worktree: Option<String>,
    pub(super) session: Option<String>,
    pub(super) client: Option<String>,
    pub(super) model: Option<String>,
    pub(super) cost: Option<f64>,
    pub(super) last_seen: Option<String>,
    pub(super) touched: Vec<String>,
    pub(super) doing: Option<String>,
    pub(super) started: String,
    pub(super) drift: Option<WorkDrift>,
    pub(super) notes: Vec<WorkNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub(super) struct WorkDrift {
    pub(super) event: String,
    pub(super) fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub(super) struct WorkNote {
    pub(super) id: String,
    pub(super) text: String,
    pub(super) session: Option<String>,
    pub(super) worktree: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub(super) struct WorkFile {
    #[serde(default = "one")]
    pub(super) v: u8,
    pub(super) runs: Vec<WorkRun>,
    pub(super) updated: String,
}

pub(super) fn one() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub(super) struct HistoryRun {
    #[serde(default = "one")]
    pub(super) v: u8,
    pub(super) run: String,
    pub(super) chunk: String,
    pub(super) plan: Option<String>,
    pub(super) session: Option<String>,
    pub(super) started: String,
    pub(super) ended: String,
    pub(super) pr: Option<i64>,
    pub(super) branch: Option<String>,
    pub(super) base: Option<String>,
    pub(super) after_handoff: bool,
    pub(super) done: bool,
    pub(super) client: Option<String>,
    pub(super) model: Option<String>,
    pub(super) cost: Option<f64>,
}

pub(super) fn read(dir: &Path) -> WorkFile {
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

pub(super) fn tmp_name(dir: &Path) -> PathBuf {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    dir.join(format!(".fael-tmp-{}-{ns}-{n}", std::process::id()))
}

pub(super) fn write_locked(dir: &Path, wf: &WorkFile) -> bool {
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
    match wf
        .runs
        .iter_mut()
        .find(|r| r.run == run.run && r.chunk == run.chunk)
    {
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

pub(super) fn lines(s: Option<String>) -> Vec<String> {
    s.unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// One live db row as a file row (cols 0-14 of the run+chunk join below).
pub(super) fn work_run(r: &rusqlite::Row) -> rusqlite::Result<WorkRun> {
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

pub(super) const RUN_COLS: &str = "r.start, c.uid, c.title, c.scope, r.branch, r.base, r.worktree, r.session, r.client, r.model, r.cost, r.last_seen, r.touched, r.touch_msg, r.started";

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
        super::work_history::record_ends(&self.conn, &dir, now);
    }

    /// After a commit that may have ended runs: drop them, append history.
    pub fn sync_ends(&self, now: &str) {
        let Some(dir) = self.wf_dir() else { return };
        super::work_history::record_ends(&self.conn, &dir, now);
    }

    /// After a touch commit: refresh touched/doing on the chunk's live runs.
    pub fn sync_touch(&self, uid: &str) {
        let Some(dir) = self.wf_dir() else { return };
        for r in collect_live(&self.conn, "c.uid = ?1 AND r.ended IS NULL", &[&uid]) {
            let mut wf = read(&dir);
            match wf
                .runs
                .iter_mut()
                .find(|e| e.run == r.run && e.chunk == r.chunk)
            {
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
        let eid: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT id, at FROM event WHERE chunk_uid = ?1 AND text = ?2 ORDER BY id DESC LIMIT 1",
                rusqlite::params![uid, text],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let Some((eid, at)) = eid else { return };
        let note = WorkNote {
            id: eid.to_string(),
            text: text.to_string(),
            session: session.filter(|s| !s.is_empty()).map(String::from),
            worktree: worktree.filter(|w| !w.is_empty()).map(String::from),
            at: Some(at),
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
