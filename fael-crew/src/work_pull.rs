//! The other half of the work-context contract (seam-switch, decision on
//! 01M8YBKN): fael's hooks stamp run telemetry only into `work.json`, so crew
//! pulls it into its own run rows when it opens a store — every crew reader
//! (board liveness, the live-seat refusal, history lines) stays on crew.db.
//! And crew writes the chunk index `chunks.json` (decision 01M913C2) fael
//! reads for claim, close, find, refs, kickoff and the overlap line, whenever
//! crew.db moved past the index's `rev`. Best-effort: an IO error writes nothing.

use super::store::Store;
use super::work_file::{WorkRun, lines, read, tmp_name};
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::path::Path;

fn chunks_path(dir: &Path) -> std::path::PathBuf {
    dir.join("chunks.json")
}

/// Live row telemetry: `(id, last_seen, model, cost, client, session, touched)`.
type Tele = (
    i64,
    Option<String>,
    Option<String>,
    Option<f64>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn merged(t: &Tele, f: &WorkRun) -> Tele {
    let newer = |db: &Option<String>, file: &Option<String>| match (db, file) {
        (Some(a), Some(b)) if b > a => Some(b.clone()),
        (None, Some(b)) => Some(b.clone()),
        _ => db.clone(),
    };
    let mut touched = lines(t.6.clone());
    for p in &f.touched {
        if !touched.contains(p) {
            touched.push(p.clone());
        }
    }
    let touched = (!touched.is_empty()).then(|| touched.join("\n"));
    (
        t.0,
        newer(&t.1, &f.last_seen),
        // the hooks' model and cost win (the client's own report); client and
        // session fill an empty column only, as the hook stamps do
        f.model.clone().or_else(|| t.2.clone()),
        f.cost.or(t.3),
        t.4.clone().or_else(|| f.client.clone()),
        t.5.clone().or_else(|| f.session.clone()),
        touched.or_else(|| t.6.clone()),
    )
}

fn pull(conn: &Connection, dir: &Path) {
    for f in read(dir).runs {
        let row: Option<Tele> = conn
            .query_row(
                "SELECT r.id, r.last_seen, r.model, r.cost, r.client, r.session, r.touched
                 FROM run r JOIN chunk c ON c.id = r.chunk
                 WHERE r.start = ?1 AND c.uid = ?2 AND r.ended IS NULL",
                rusqlite::params![f.run, f.chunk],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .ok();
        let Some(t) = row else { continue };
        let m = merged(&t, &f);
        if m != t {
            let _ = conn.execute(
                "UPDATE run SET last_seen = ?2, model = ?3, cost = ?4, client = ?5,
                 session = ?6, touched = ?7 WHERE id = ?1",
                rusqlite::params![m.0, m.1, m.2, m.3, m.4, m.5, m.6],
            );
        }
    }
}

/// One `chunks.json` entry (the reader's shape is fael-core's `ChunkEntry`).
#[derive(serde::Serialize)]
struct Entry {
    uid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    seq: i64,
    plan: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    app: Option<String>,
    plan_title: String,
    plan_state: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    brief: Option<String>,
    state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    wait_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wait_until: Option<String>,
    after: Vec<String>,
    pair: Vec<String>,
    issues: Vec<String>,
    scope: Vec<String>,
}

fn rev(conn: &Connection) -> Option<i64> {
    conn.query_row("SELECT COALESCE(MAX(id), 0) FROM event", [], |r| r.get(0))
        .ok()
}

fn index_rev(dir: &Path) -> Option<i64> {
    #[derive(serde::Deserialize)]
    struct Head {
        rev: Option<i64>,
    }
    let text = std::fs::read_to_string(chunks_path(dir)).ok()?;
    serde_json::from_str::<Head>(&text).ok()?.rev
}

fn edges(conn: &Connection) -> rusqlite::Result<Vec<(String, String, String)>> {
    let mut q = conn.prepare(
        "SELECT a.uid, COALESCE(b.uid, ''), e.kind FROM edge e JOIN chunk a ON a.id = e.src
         LEFT JOIN chunk b ON b.id = e.dst WHERE e.kind IN ('after', 'pair')",
    )?;
    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect()
}

fn entries(conn: &Connection) -> rusqlite::Result<Vec<Entry>> {
    let mut issues: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut q = conn.prepare(
        "SELECT c.uid, i.row_id FROM chunk_issue i JOIN chunk c ON c.id = i.chunk ORDER BY i.rowid",
    )?;
    for r in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
        let (uid, id) = r?;
        issues.entry(uid).or_default().push(id);
    }
    let (mut after, mut pair): (BTreeMap<_, Vec<_>>, BTreeMap<_, Vec<_>>) = Default::default();
    for (a, b, kind) in edges(conn)? {
        if kind == "after" {
            after.entry(a).or_default().push(b);
        } else if !b.is_empty() {
            pair.entry(a.clone()).or_default().push(b.clone());
            pair.entry(b).or_default().push(a);
        }
    }
    let mut q = conn.prepare(
        "SELECT c.uid, c.label, c.seq, p.name, p.app, p.title, p.state, c.title, c.brief,
                c.state, c.wait_on, c.wait_until, c.scope
         FROM chunk c JOIN plan p ON p.id = c.plan ORDER BY p.id, c.seq",
    )?;
    let rows = q.query_map([], |r| {
        let uid: String = r.get(0)?;
        let state: String = r.get(9)?;
        let open = !matches!(state.as_str(), "done" | "dropped" | "replaced");
        let app: String = r.get(4)?;
        Ok(Entry {
            label: r.get(1)?,
            seq: r.get(2)?,
            plan: r.get(3)?,
            app: (!app.is_empty()).then_some(app),
            plan_title: r.get(5)?,
            plan_state: r.get(6)?,
            title: r.get(7)?,
            brief: open.then(|| r.get(8)).transpose()?,
            state,
            wait_on: r.get(10)?,
            wait_until: r.get(11)?,
            after: after.get(&uid).cloned().unwrap_or_default(),
            pair: pair.get(&uid).cloned().unwrap_or_default(),
            issues: issues.get(&uid).cloned().unwrap_or_default(),
            scope: lines(r.get(12)?),
            uid,
        })
    })?;
    let mut out: Vec<Entry> = rows.collect::<rusqlite::Result<_>>()?;
    // one order across plans: plan by plan, each in its own seq
    for (i, e) in out.iter_mut().enumerate() {
        e.seq = i as i64;
    }
    Ok(out)
}

fn write_index(conn: &Connection, dir: &Path) {
    let Some(rev) = rev(conn) else { return };
    if index_rev(dir) == Some(rev) {
        return;
    }
    let Ok(chunks) = entries(conn) else { return };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let doc = serde_json::json!({"v": 1, "rev": rev, "chunks": chunks, "updated": now.to_string()});
    let tmp = tmp_name(dir);
    if std::fs::write(&tmp, doc.to_string()).is_ok() {
        let _ = std::fs::rename(&tmp, chunks_path(dir));
    }
}

impl Store {
    /// On open: the hooks' telemetry from `work.json` into the live run rows.
    pub(super) fn pull_telemetry(&self) {
        if let Some(dir) = &self.dir {
            pull(&self.conn, dir);
            super::work_history::backfill(&self.conn, dir);
        }
    }

    /// After `run end R [--cost]`: the ends, and with a cost the rows the
    /// agent's `done` already ended get it too.
    pub(super) fn sync_run_end(&self, now: &str, run: &str, cost: bool) {
        self.sync_ends(now);
        if let (Some(dir), true) = (&self.dir, cost) {
            super::work_history::recost(&self.conn, dir, run);
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        if let Some(dir) = &self.dir {
            write_index(&self.conn, dir);
        }
    }
}
