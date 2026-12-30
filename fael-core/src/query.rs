//! find · brief · keys · render — what the CLI, MCP and hooks show, built on `read()`'s `Log`.
//! Deterministic: newest first by `id` (never `ts` — clocks differ across machines).
//!
//! Thin entry only — the filter type lives here, the verbs in `query/`:
//! `select` (find/brief/kickoff/push/gone over row sets), `matching` (path and
//! glob primitives), `render` (token-budgeted markdown), `lookup` (resolve,
//! keys, query, warnings), `stale` (backticked paths gone from disk),
//! `md` (id citations in markdown prose), `focus` (push buckets + row cap),
//! `explain` (why a find came
//! back empty, when a short list shows bodies).

mod chunks;
mod explain;
mod focus;
mod fold;
mod keyhint;
mod lookup;
mod matching;
mod md;
mod push;
mod refs;
mod render;
mod revisit;
mod row_json;
mod select;
mod shape;
mod stale;
mod wide;

pub use chunks::{PLAN_KICKOFF_ROWS, handoff_first};
pub use explain::{closed_fallback, file_stem_fallback, json_note, nearest, why_empty};
pub use focus::{
    Background, Bucket, CUT_BUDGET, CUT_CAP, CUT_HUB_PEEK, Focus, Hidden, PUSH_BACKGROUND,
    PUSH_HUB_PEEK, PUSH_HUB_ROWS, Prior, PushPolicy, Selection, bucket, on_work, select,
    select_with,
};
pub use keyhint::{key_hints, names_key};
pub use lookup::{
    KeyUse, NO_ROW_WITH_ID, chunk_stem, fat_reasons, keys, levenshtein, query, resolve,
    resolve_identity, resolve_row, warnings,
};
pub use matching::{glob, has_regex_chars, regex_hint};
pub use md::{MdRef, phantom_md_refs};
pub use push::{push, push_tiered};
pub use refs::{Ref, followers, id_tokens, phantom_refs, ref_state, successors};
pub use render::{
    Abbrev, Cut, PUSH_TITLE_CHARS, abbrev, est_tokens, push_line, push_title, render, render_full,
    render_full_page, render_page, render_push, restored,
};
pub use revisit::{
    RECHECK_DAYS, due, is_date, row_due, row_untouched, row_waiting, today, waiting, waiting_line,
    with_due,
};
pub use row_json::{closed_why, json_line, json_lines, row_state};
pub use select::{
    Urgent, UrgentChange, brief, closed, cmp_rows, find, fresh_ts, freshness, gone, gone_files,
    kickoff, page, plan_anchor, ranked, resolve_urgent, reverted, superseded,
};
pub use shape::add_gate;
pub(crate) use stale::has_extension;
pub use stale::{backtick_paths, code_spans, fix_close, stale_refs};
pub use wide::parse_recall;

/// What `find` narrows by. Every field is optional; `files` holds normalised refs.
#[derive(Debug, Default, Clone)]
pub struct Filter {
    /// whitespace-split words, every one a case-insensitive substring of
    /// `text` or `title`, in any order
    pub text: Option<String>,
    /// exact · dir prefix (a zone) · glob — any one matching any row file is a hit
    pub files: Vec<String>,
    /// Redis glob over `key`
    pub key: Option<String>,
    pub kind: Option<String>,
    /// lower bound on `ts`, as a prefix: `2026-09` or `2026-09-20`
    pub since: Option<String>,
    pub by: Option<String>,
    /// who the row routes to (`issue --to <who>`) — lowercased, matched like
    /// session start (`to_matches`): a full writer id or its name part, either way
    pub to: Option<String>,
    /// only rows carrying `--revisit`: `Some("")` = any of them, `Some(q)` =
    /// a case-insensitive substring (`find --revisit[=text]`)
    pub revisit: Option<String>,
    /// opt-in wider recall: `Some("wide")` unions the exact hits, rows
    /// sharing a key with one, and the text match off any file
    pub recall: Option<String>,
    /// show closed and superseded rows too
    pub all: bool,
    /// Postgres-style paging, applied after ranking before render
    /// (`page()`): at most this many rows …
    pub limit: Option<usize>,
    /// … skipping this many ranked rows first
    pub offset: usize,
}

impl Filter {
    /// No narrowing at all — `find` then answers with the session brief.
    /// Paging is not narrowing: `find --limit 2` still briefs, just shorter.
    pub fn is_empty(&self) -> bool {
        // a blank query holds no word, so it narrows nothing
        self.text.as_deref().is_none_or(|t| t.trim().is_empty())
            && self.files.is_empty()
            && self.key.is_none()
            && self.kind.is_none()
            && self.since.is_none()
            && self.by.is_none()
            && self.to.is_none()
            && self.revisit.is_none()
    }
}
