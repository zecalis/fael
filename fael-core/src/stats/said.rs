//! Yield per line kind (PLAN-fael-say-gate chunk 3): of the lines a hook
//! said (`said` on its usage line), how many the same session acted on
//! after. Earned per kind (SPEC-fael-say-gate):
//!
//! - `row` / `brief` / `note` — the id was in context at an edit
//!   (`in_context`, `in_context_notes`) or retired within a day
//! - `ask` — the id was closed, superseded or bumped within a day
//! - `cited` (PLAN-fael-agent-ergonomics chunk 5) — the id was closed,
//!   superseded or bumped within a day, like `ask`: the line already names
//!   the close, so earning is the close itself
//! - `pointer` / `bodies` — a later pull (`found` line) by that key / an id
//!   (legacy: no hook says either now; old usage still tallies)
//! - `finding` (PLAN-fael-experience-loop chunk 2) — the session filed an
//!   issue naming the finding's file after it
//! - `fixed` / `fixcommit` (experience-loop chunk 5) — the session filed an issue after it
//!   (`fixcommit` is legacy: no hook says it now)
//! - `notice` — the session filed a row after it
//! - `overlap` / `inbox` / `checkpoint` / `briefdrift` — the session ran
//!   `fael chunk note` within 30 minutes after it (a chunk note is no ledger
//!   row; its `call` usage line is the evidence)
//! - `retired` — the session filed a decision after it
//! - `held` — no hook says it now; old entries earn like `ask`
//!
//! The kinds are `SayKind` (`kind.rs`), shared with the hook that says them:
//! the rule per kind is `SayKind::earned`, and the tally below matches on it
//! with no `_` arm, so a kind cannot be said and silently go untallied.
//!
//! The push no longer says `count`, `merge`, `carry` or `promote` (#247,
//! #338): their old usage entries are skipped, not tallied.
//!
//! An upper bound: the agent may have done it anyway — use it only to cut.
//!
//! Cost and event (`said_yield.rs`): an entry may carry `t`, its share of the
//! line's `est_tokens` (the entries of one line sum to the line's tokens), and
//! the usage line names its `event`. Each kind keeps `tokens` — the sum of `t`,
//! 0 for entries written before `t` existed, so tokens are real only from that
//! change on — and `by_event`: said, earned and tokens per event. Earned by
//! event uses the kind's own rule, so yield by event is retroactive: it reads
//! every usage line in the window. Tokens ride on the entry the line names; a
//! `brief` entry names its rows by the line's `ids`, and its `t` is counted
//! once, on the first.
//!
//! Pure: kept usage rows and loaded logs in.

use super::acted::count as acted_count;
use super::capture::mine;
use super::kind::{Earned, SayKind};
use super::parse::Parsed;
use super::retire::{CHUNK_NOTE_WINDOW_MS, RETIRE_WINDOW_MS, retire_times};
use super::said_yield::tally;
pub use super::said_yield::{EventYield, KindYield};
use super::touch::Touches;
use crate::{Log, Row, ts_ms};
use std::collections::{BTreeMap, HashMap, HashSet};

/// A pull's query, from its `found` line.
pub(super) struct Pull<'a> {
    pub(super) ms: i64,
    pub(super) key: Option<&'a str>,
    pub(super) files: Vec<&'a str>,
    /// The id a `find <id>` named, comma-joined for several.
    pub(super) id: Option<&'a str>,
}

type Session<'a> = (&'a str, &'a str);

/// The session id a usage line carries: a hook's transcript path
/// (`…/<id>.jsonl`) and a pull's bare `$CLAUDE_CODE_SESSION_ID` share the stem.
fn session(v: &serde_json::Value) -> Option<&str> {
    let s = v["session"].as_str()?;
    Some(
        std::path::Path::new(s)
            .file_stem()
            .and_then(|f| f.to_str())
            .unwrap_or(s),
    )
}

fn session_raw(v: &serde_json::Value) -> Option<&str> {
    v["session"].as_str()
}

pub(super) fn strs<'a>(v: &'a serde_json::Value, k: &str) -> impl Iterator<Item = &'a str> {
    v[k].as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| i.as_str())
}

/// A pull that takes the call a count line printed. Its key is
/// `<files>|<what>`: `file` (`fael find --files <files>`), `dir:<dirs>`
/// (`--files src/`), `key:<key>` (`--key <key>`), `keys` (`--key <key>`, up to
/// three named — any key pull counts, an upper bound like the rest). The
/// pull's files are normalised (`src/` reads `src`), so a path covers a file
/// at a `/` boundary: `src` covers `src/a.rs`, `src/a` does not.
pub(super) fn counted(key: &str, p: &Pull) -> bool {
    let (files, what) = key.split_once('|').unwrap_or((key, "file"));
    let covers = |f: &str| {
        let f = f.trim_end_matches('/');
        files
            .split(',')
            .any(|k| k == f || k.strip_prefix(f).is_some_and(|r| r.starts_with('/')))
    };
    match what.strip_prefix("key:") {
        Some(k) => p.key == Some(k),
        None if what == "keys" => p.key.is_some(),
        None => p.files.iter().any(|f| covers(f)),
    }
}

/// `ask` split by whether its row sat on a hub file — the same earned, so the
/// two read against one bar. Only asks whose push recorded `feat` count.
pub const ASK_SPLIT: [&str; 2] = ["ask:hub", "ask:file"];

/// Whether the session filed a row `pick` takes after `ms`.
fn filed_after(
    log: Option<&Log>,
    s: Option<Session>,
    ms: i64,
    pick: impl Fn(&Row) -> bool,
) -> bool {
    log.is_some_and(|l| {
        l.rows.iter().any(|r| {
            // cheap tests first: the log is scanned once per said entry
            pick(r)
                && r.session().is_some()
                && s.is_some_and(|(_, s)| mine(r, s, None))
                && ts_ms(&r.ts).is_some_and(|t| t >= ms)
        })
    })
}

/// When a usage line is an accepted `fael chunk note` call.
fn chunk_note_ms(v: &serde_json::Value, any: bool) -> Option<i64> {
    let is = v["event"] == "call" && v["cmd"] == "chunk" && (any || v["sub"] == "note");
    (is && v["outcome"] == "ok")
        .then(|| v["ts"].as_str().and_then(ts_ms))
        .flatten()
}

/// What each session did, read off its usage lines: ids in context at an
/// edit, pulls, the accepted `fael chunk note` times, and the time of its
/// last accepted `fael chunk` call.
#[allow(clippy::type_complexity)]
fn index(
    parsed: &Parsed,
) -> (
    HashSet<(Session<'_>, &str)>,
    HashMap<Session<'_>, Vec<Pull<'_>>>,
    HashMap<Session<'_>, Vec<i64>>,
    HashMap<Session<'_>, i64>,
) {
    let mut in_ctx: HashSet<(Session, &str)> = HashSet::new();
    let mut pulls: HashMap<Session, Vec<Pull>> = HashMap::new();
    // every accepted chunk note per session: a note earns at most the lines
    // said inside the window before it
    let mut notes: HashMap<Session, Vec<i64>> = HashMap::new();
    // and the latest accepted chunk call of any verb
    let mut last_chunk: HashMap<Session, i64> = HashMap::new();
    // call lines ride apart in `parsed.calls`: chain them here — the chunk
    // note times and last-chunk call below read only those, everything else
    // reads only `kept`. Order across the two slices never matters: notes
    // are matched with `any` and the last call with `max`.
    for v in parsed.kept.iter().chain(parsed.calls.iter()) {
        let (Some(repo), Some(s)) = (v["repo"].as_str(), session(v)) else {
            continue;
        };
        if let Some(ms) = chunk_note_ms(v, false) {
            notes.entry((repo, s)).or_default().push(ms);
        }
        if let Some(ms) = chunk_note_ms(v, true) {
            last_chunk
                .entry((repo, s))
                .and_modify(|m| *m = (*m).max(ms))
                .or_insert(ms);
        }
        if v["event"] == "in-context" {
            let ids = strs(v, "in_context").chain(strs(v, "in_context_notes"));
            in_ctx.extend(ids.map(|id| ((repo, s), id)));
        } else if v.get("found").is_some()
            && let Some(ms) = v["ts"].as_str().and_then(ts_ms)
        {
            let q = &v["q"];
            pulls.entry((repo, s)).or_default().push(Pull {
                ms,
                key: q["key"].as_str(),
                files: strs(q, "files").collect(),
                id: q["id"].as_str(),
            });
        }
    }
    (in_ctx, pulls, notes, last_chunk)
}

/// Each repo's note ids, so a `row` said entry joins by lookup, not by scan.
fn note_ids(logs: &HashMap<String, Log>) -> HashMap<&str, HashSet<&str>> {
    logs.iter()
        .map(|(repo, l)| {
            let notes = l.rows.iter().filter(|r| r.kind == "note");
            (repo.as_str(), notes.map(|r| r.id.as_str()).collect())
        })
        .collect()
}

pub(super) fn yields(parsed: &Parsed, logs: &HashMap<String, Log>) -> BTreeMap<String, KindYield> {
    let (in_ctx, pulls, chunk_notes, last_chunk) = index(parsed);
    let touches = Touches::index(parsed);
    let gone: HashMap<&str, HashMap<&str, i64>> = logs
        .iter()
        .map(|(repo, log)| (repo.as_str(), retire_times(log)))
        .collect();
    let notes = note_ids(logs);
    let mut out: BTreeMap<String, KindYield> = SayKind::buckets()
        .map(|k| (k.to_string(), KindYield::default()))
        .collect();
    for v in &parsed.kept {
        let (Some(repo), Some(ms), Some(said)) = (
            v["repo"].as_str(),
            v["ts"].as_str().and_then(ts_ms),
            v["said"].as_array(),
        ) else {
            continue;
        };
        let s = session(v).map(|s| (repo, s));
        let log = logs.get(repo);
        let retired = |id: &str| {
            gone.get(repo)
                .and_then(|t| t.get(id))
                .is_some_and(|g| *g >= ms && *g - ms <= RETIRE_WINDOW_MS)
        };
        let noted = s.and_then(|s| chunk_notes.get(&s)).is_some_and(|ns| {
            ns.iter()
                .any(|n| *n >= ms && *n - ms <= CHUNK_NOTE_WINDOW_MS)
        });
        let pulled = |hit: &dyn Fn(&Pull) -> bool| {
            s.and_then(|s| pulls.get(&s))
                .is_some_and(|ps| ps.iter().any(|p| p.ms >= ms && hit(p)))
        };
        // a brief names no key: its rows are the line's `ids`
        // the entry's `t` goes on the first of the entries it expands to
        let event = v["event"].as_str();
        let entries = said.iter().flat_map(|e| {
            let (kind, key) = (e["kind"].as_str().unwrap_or(""), e["key"].as_str());
            let t = e["t"].as_u64().unwrap_or(0) as usize;
            match (kind, key) {
                ("brief", None) => strs(v, "ids")
                    .enumerate()
                    .map(|(i, id)| ("brief", id, if i == 0 { t } else { 0 }))
                    .collect(),
                _ => vec![(kind, key.unwrap_or(""), t)],
            }
        });
        for (name, key, tokens) in entries {
            // a name no hook says any more (count, merge, carry, promote) is skipped
            let Some(kind) = SayKind::parse(name) else {
                continue;
            };
            // the generic clause names no row: nothing to join it to
            if kind == SayKind::Ask && key == "*" {
                continue;
            }
            let used = |id: &str| s.is_some_and(|s| in_ctx.contains(&(s, id))) || retired(id);
            // a brief row also counts a cite, a find of the id, or a read/edit of
            // its files (issue 01M5ZGYRQ): a read-only session is no miss
            let handed = |id: &str| {
                used(id) || session_raw(v).is_some_and(|raw| touches.acted(repo, raw, id, log))
            };
            let note = kind == SayKind::Row && notes.get(repo).is_some_and(|n| n.contains(key));
            let bucket = if note { "note" } else { kind.name() };
            let earned = match kind.earned() {
                Earned::InContext if kind == SayKind::Brief => handed(key),
                Earned::InContext => used(key),
                Earned::Retired => retired(key),
                // an issue the session filed on the finding's file after it
                Earned::FiledIssueOnFile => filed_after(log, s, ms, |r| {
                    r.kind == "issue" && r.files.iter().any(|f| f == key)
                }),
                Earned::FiledIssue => filed_after(log, s, ms, |r| r.kind == "issue"),
                Earned::FiledDecision => filed_after(log, s, ms, |r| r.kind == "decision"),
                Earned::FiledAny => filed_after(log, s, ms, |_| true),
                Earned::ChunkNote => noted,
                Earned::ChunkCall => s.and_then(|s| last_chunk.get(&s)).is_some_and(|n| *n >= ms),
                Earned::Pulled => pulled(&|p| p.key == Some(key)),
                Earned::PulledId => pulled(&|p| p.id.is_some()),
                Earned::PickedUp => {
                    let named = |p: &Pull| p.id.is_some_and(|i| i.split(',').any(|i| i == key));
                    retired(key) || pulled(&named)
                }
            };
            tally(&mut out, bucket, event, earned, tokens);
            // the same ask split by the file it sat on: `hub` as the push
            // recorded it (`feat`), so the split never re-derives a hub
            if let Some(hub) = (kind == SayKind::Ask)
                .then(|| v["feat"][key]["hub"].as_bool())
                .flatten()
            {
                tally(
                    &mut out,
                    ASK_SPLIT[usize::from(!hub)],
                    event,
                    earned,
                    tokens,
                );
            }
        }
    }
    // r2: stamped retires ride on `held`, beside the unchanged `earned`
    // rule above — rows before r1 have no stamp and never count here.
    let acted = acted_count(logs, &parsed.first_seen);
    if !acted.is_empty()
        && let Some(held) = out.get_mut("held")
    {
        held.acted = acted;
    }
    out
}

#[cfg(test)]
#[path = "said_earned_tests.rs"]
pub(super) mod tests;
