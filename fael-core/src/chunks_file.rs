//! Fael-owned chunk index (decision 01M913C2, contract addition to §5a):
//! `<journal>/chunks.json` v1 beside `work.json`. A workflow tool (fael crew)
//! writes it whole on every chunk change; core only reads it — `claim next`,
//! `close`'s chunk warning, `refs`, `find`'s owner lookup, `kickoff PLAN`
//! and the overlap hook. Absent or unparsable = no chunks (fail-open, as
//! with no crew installed). Unknown fields are ignored (must-ignore, §5h).

use std::path::{Path, PathBuf};

/// The index file: `<journal>/chunks.json`, else `<root>/.fael/chunks.json`.
pub fn chunks_path(dir: &Path) -> PathBuf {
    dir.join("chunks.json")
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChunkEntry {
    pub uid: String,
    #[serde(default)]
    pub label: Option<String>,
    /// Plan order across the repo (the board's `seq`).
    #[serde(default)]
    pub seq: i64,
    /// The plan's name (`plan:<name>:…` keys name it).
    #[serde(default)]
    pub plan: String,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub plan_title: String,
    /// `parked` holds every chunk of the plan.
    #[serde(default)]
    pub plan_state: String,
    #[serde(default)]
    pub title: String,
    /// Written for unfinished chunks only (bounded file).
    #[serde(default)]
    pub brief: Option<String>,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub wait_on: Option<String>,
    #[serde(default)]
    pub wait_until: Option<String>,
    /// Uids this chunk runs after.
    #[serde(default)]
    pub after: Vec<String>,
    /// Uids it pairs with (one team, one declared scope).
    #[serde(default)]
    pub pair: Vec<String>,
    /// Ledger row ids it links (`chunk add/edit --issue`).
    #[serde(default)]
    pub issues: Vec<String>,
    #[serde(default)]
    pub scope: Vec<String>,
}

impl ChunkEntry {
    /// `app/name`, or the bare name: how `chunk show` names the plan.
    pub fn plan_shown(&self) -> String {
        match self.app.as_deref().filter(|a| !a.is_empty()) {
            Some(a) => format!("{a}/{}", self.plan),
            None => self.plan.clone(),
        }
    }

    /// Not done, dropped or replaced.
    pub fn unfinished(&self) -> bool {
        !matches!(self.state.as_str(), "done" | "dropped" | "replaced")
    }
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChunksFile {
    #[serde(default)]
    pub v: u8,
    #[serde(default)]
    pub chunks: Vec<ChunkEntry>,
    #[serde(default)]
    pub updated: String,
}

/// Fail-open read, sorted by `seq`.
pub fn read(dir: &Path) -> ChunksFile {
    let mut cf: ChunksFile = std::fs::read_to_string(chunks_path(dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    cf.chunks.sort_by_key(|c| c.seq);
    cf
}

/// A chunk's brief, as `chunk show` prints the fields core reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brief {
    pub uid: String,
    pub title: String,
    pub brief: String,
    pub plan: String,
    pub plan_title: String,
}

fn brief_of(c: &ChunkEntry) -> Brief {
    Brief {
        uid: c.uid.clone(),
        title: c.title.clone(),
        brief: c.brief.clone().unwrap_or_default(),
        plan: c.plan_shown(),
        plan_title: c.plan_title.clone(),
    }
}

/// Is `tok` a chunk uid, or the prefix of one? The index, then the live runs.
pub fn is_chunk(dir: &Path, tok: &str) -> bool {
    let t = tok.to_uppercase();
    if t.is_empty() {
        return false;
    }
    read(dir).chunks.iter().any(|c| c.uid.starts_with(&t))
        || crate::work_file::read(dir)
            .runs
            .iter()
            .any(|r| r.chunk.starts_with(&t))
}

/// `key` as a uid, a label held by one chunk, or a uid prefix held by one.
pub fn brief(dir: &Path, key: &str) -> Option<Brief> {
    let cf = read(dir);
    if let Some(c) = cf.chunks.iter().find(|c| c.uid == key) {
        return Some(brief_of(c));
    }
    let one = |hits: Vec<&ChunkEntry>| (hits.len() == 1).then(|| brief_of(hits[0]));
    let labelled: Vec<&ChunkEntry> = cf
        .chunks
        .iter()
        .filter(|c| c.label.as_deref() == Some(key))
        .collect();
    if !labelled.is_empty() {
        return one(labelled);
    }
    let prefix_ok =
        key.starts_with('0') && key.len() >= 8 && key.chars().all(|x| x.is_ascii_alphanumeric());
    if !prefix_ok {
        return None;
    }
    let k = key.to_uppercase();
    one(cf.chunks.iter().filter(|c| c.uid.starts_with(&k)).collect())
}

/// Ledger row ids chunk `uid` links.
pub fn issues(dir: &Path, uid: &str) -> Vec<String> {
    read(dir)
        .chunks
        .into_iter()
        .find(|c| c.uid == uid)
        .map(|c| c.issues)
        .unwrap_or_default()
}

/// Unfinished chunks linked to ledger row `row_id` — `(uid, state)`.
pub fn linked_open(dir: &Path, row_id: &str) -> Vec<(String, String)> {
    read(dir)
        .chunks
        .into_iter()
        .filter(|c| c.unfinished() && c.issues.iter().any(|i| i == row_id))
        .map(|c| (c.uid, c.state))
        .collect()
}

/// Ready to start today: its plan not parked, open (or a data wait now due),
/// every `after` chunk done or dropped.
pub fn ready(cf: &ChunksFile, c: &ChunkEntry, today: &str) -> bool {
    if c.plan_state == "parked" {
        return false;
    }
    let due = c.wait_until.as_deref().is_some_and(|u| u <= today);
    let state_ok = match (c.state.as_str(), c.wait_on.as_deref()) {
        ("open", _) => true,
        ("waiting", Some("data")) => due,
        _ => false,
    };
    state_ok
        && c.after.iter().all(|a| {
            cf.chunks
                .iter()
                .find(|x| &x.uid == a)
                .is_some_and(|x| x.state == "done" || x.state == "dropped")
        })
}

/// What `fael kickoff PLAN-x.md` prints for plan `x`: the chunk this worktree
/// holds, else the plan's first ready chunk. `None` when the plan is unknown.
pub fn kickoff_text(dir: &Path, plan_name: &str, worktree: &str, today: &str) -> Option<String> {
    let cf = read(dir);
    if !cf.chunks.iter().any(|c| c.plan == plan_name) {
        return None;
    }
    let held = crate::work_read::held(dir, worktree, "");
    if !held.is_empty() {
        let mut out = String::new();
        for r in &held {
            out.push_str(&format!(
                "you hold chunk {} — {} (run {})\n",
                r.chunk, r.title, r.run
            ));
        }
        out.push_str(&format!(
            "resume it: `fael chunk start {}` (prints the brief and the chunk rules)\n\n",
            held[0].chunk
        ));
        return Some(out);
    }
    let first = cf
        .chunks
        .iter()
        .filter(|c| c.plan == plan_name)
        .find(|c| ready(&cf, c, today));
    Some(match first {
        Some(c) => {
            let mut out = format!("next chunk: {} — {}\n", c.uid, c.title);
            let brief = c.brief.as_deref().unwrap_or_default();
            if !brief.is_empty() && brief != c.title {
                out.push_str(&format!("> {}\n", brief.lines().next().unwrap_or_default()));
            }
            out.push_str(&format!(
                "start it: `fael chunk start {}` (prints the brief and the chunk rules)\n\n",
                c.uid
            ));
            out
        }
        None => format!(
            "no chunk of {plan_name} is ready — `fael plan export {plan_name}` shows each state\n\n"
        ),
    })
}

#[cfg(test)]
#[path = "chunks_file_tests.rs"]
mod tests;
