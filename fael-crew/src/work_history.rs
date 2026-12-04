//! crew's run-history writer (§5b): ended runs leave `work.json` and get one
//! `runs.jsonl` line each. Split out of `work_file.rs` at the size cap.

use super::work_file::{HistoryRun, RUN_COLS, WorkRun, read, runs_path, work_run, write_locked};
use rusqlite::Connection;
use std::path::Path;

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

fn ended_one(conn: &Connection, id: &str, uid: &str) -> Option<EndedRow> {
    ended_where(
        conn,
        "r.start = ?1 AND c.uid = ?2 AND r.ended IS NOT NULL",
        &[&id, &uid],
    )
    .pop()
}

/// `after_handoff`: the chunk is after one whose agent done/review word predates the run.
fn after_handoff(conn: &Connection, chunk: i64, started: &str) -> bool {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM edge g JOIN chunk d ON d.id = g.dst JOIN event e ON e.chunk_uid = d.uid WHERE g.src = ?1 AND g.kind = 'after' AND e.by = 'agent' AND e.to_state IN ('done', 'review') AND COALESCE(e.text, '') != '' AND julianday(e.at) < julianday(?2))", rusqlite::params![chunk, started], |r| r.get(0)).unwrap_or(false)
}

/// `done`: an agent done/review event fell inside the run's span.
fn run_done(conn: &Connection, uid: &str, started: &str, ended: &str) -> bool {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM event e WHERE e.chunk_uid = ?1 AND e.by = 'agent' AND e.to_state IN ('done', 'review') AND julianday(e.at) >= julianday(?2) AND julianday(e.at) <= julianday(?3))", rusqlite::params![uid, started, ended], |r| r.get(0)).unwrap_or(false)
}

/// A run row's key: a pair's chunks share one `start`, so the run id alone
/// is not unique.
type Key = (String, String);

fn key(e: &EndedRow) -> Key {
    (e.run.run.clone(), e.run.chunk.clone())
}

/// The history line for one ended row, as crew.db holds it now.
fn line(conn: &Connection, e: &EndedRow) -> Option<String> {
    let plan: Option<String> = conn
        .query_row(
            "SELECT p.name FROM chunk c JOIN plan p ON p.id = c.plan WHERE c.id = ?1",
            [e.chunk_id],
            |r| r.get(0),
        )
        .ok();
    let h = HistoryRun {
        v: 1,
        run: e.run.run.clone(),
        chunk: e.run.chunk.clone(),
        plan,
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
    serde_json::to_string(&h).ok()
}

/// The lines already written, by key: the last one wins (readers dedupe alike).
fn known(dir: &Path) -> std::collections::BTreeMap<Key, serde_json::Value> {
    std::fs::read_to_string(runs_path(dir))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| {
            let k = (
                v.get("run")?.as_str()?.to_string(),
                v.get("chunk")?.as_str()?.to_string(),
            );
            Some((k, v))
        })
        .collect()
}

fn append(dir: &Path, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(runs_path(dir))
    {
        for l in lines {
            let _ = writeln!(f, "{l}");
        }
    }
}

/// Runs the db holds ended: drop them from the file, append one history line
/// each. An already-written row gets a new line only when its cost moved (a
/// launcher's `run end --cost` after the agent's `done`); the last line wins.
pub(super) fn record_ends(conn: &Connection, dir: &Path, now: &str) {
    let mut ended = ended_at(conn, now);
    // Reconcile: a file run the db holds ended never stays listed — heals a
    // crash between the file write and the history append, or a missed site.
    let mut seen: std::collections::BTreeSet<Key> = ended.iter().map(key).collect();
    for r in read(dir).runs {
        let k = (r.run.clone(), r.chunk.clone());
        if !seen.contains(&k)
            && let Some(e) = ended_one(conn, &r.run, &r.chunk)
        {
            seen.insert(k);
            ended.push(e);
        }
    }
    if ended.is_empty() {
        return;
    }
    let known = known(dir);
    let fresh: Vec<String> = ended
        .iter()
        .filter(|e| match known.get(&key(e)) {
            None => true,
            Some(v) => v.get("cost").and_then(|c| c.as_f64()) != e.run.cost,
        })
        .filter_map(|e| line(conn, e))
        .collect();
    let gone: std::collections::BTreeSet<Key> = ended.iter().map(key).collect();
    let mut wf = read(dir);
    wf.runs
        .retain(|r| !gone.contains(&(r.run.clone(), r.chunk.clone())));
    wf.v = 1;
    if write_locked(dir, &wf) {
        append(dir, &fresh);
    }
}

/// A clone whose history file was never written (runs that ended before the
/// contract existed): one line per ended run, once.
pub(super) fn backfill(conn: &Connection, dir: &Path) {
    if runs_path(dir).exists() {
        return;
    }
    let all = ended_where(conn, "r.ended IS NOT NULL", &[]);
    let lines: Vec<String> = all.iter().filter_map(|e| line(conn, e)).collect();
    append(dir, &lines);
}

/// `run end R --cost` on rows already ended: their cost moved, re-append.
pub(super) fn recost(conn: &Connection, dir: &Path, run: &str) {
    let known = known(dir);
    let lines: Vec<String> = ended_where(conn, "r.start = ?1 AND r.ended IS NOT NULL", &[&run])
        .iter()
        .filter(|e| {
            known
                .get(&key(e))
                .is_some_and(|v| v.get("cost").and_then(|c| c.as_f64()) != e.run.cost)
        })
        .filter_map(|e| line(conn, e))
        .collect();
    append(dir, &lines);
}
