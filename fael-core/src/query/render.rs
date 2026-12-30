use super::fold::{Folds, fold, folded};
use super::row_json::close_notes;
use super::{closed, followers, reverted, successors, superseded};
use crate::{Log, Row};
use std::collections::{HashMap, HashSet};

/// Estimated tokens — derived at read time, never stored (every model's tokenizer differs).
/// An id-like run (≥ 6 chars of `0-9A-Z` mixing digits and letters — a ULID
/// prefix) costs ~1 token per 2 chars: tokenizers split random base32 far
/// finer than prose, and ids ride on every pushed row.
// Chunk-6 token rule (PLAN-fael-durable-log §6.3): `est_tokens` is the ruler,
// not the scale. The three divisors below are frozen — changing one moves the
// chunk-6 baseline and every budget, so new model numbers arrive only as free
// `real_tokens` (chunk 3a), never as formula edits. No per-language tables:
// every non-Latin alphabet reads ≈ 1 char/token already.
// est is the anchor unit (like USD with an exchange table) — see the est →
// Claude 5 / Haiku 4.5 / o200k rates in docs/architecture.md §5 (frozen
// 2026-09-28, not maintained); clients with `usage` get `real_tokens` instead.
const ASCII_BYTES_PER_TOKEN: usize = 4;
const OTHER_CHARS_PER_TOKEN: usize = 1;
const ID_CHARS_PER_TOKEN: usize = 2;
pub fn est_tokens(s: &str) -> usize {
    let (mut ascii, mut other, mut ids) = (0usize, 0usize, 0usize);
    let mut run = String::new();
    let flush = |run: &mut String, ascii: &mut usize, ids: &mut usize| {
        let b = run.as_bytes();
        let id_like = b.len() >= 6
            && b.iter().any(u8::is_ascii_digit)
            && b.iter().any(u8::is_ascii_uppercase);
        if id_like {
            *ids += b.len().div_ceil(ID_CHARS_PER_TOKEN);
        } else {
            *ascii += b.len();
        }
        run.clear();
    };
    for c in s.chars() {
        if c.is_ascii_digit() || c.is_ascii_uppercase() {
            run.push(c);
            continue;
        }
        flush(&mut run, &mut ascii, &mut ids);
        if c.is_ascii() {
            ascii += 1;
        } else {
            other += 1;
        }
    }
    flush(&mut run, &mut ascii, &mut ids);
    ascii.div_ceil(ASCII_BYTES_PER_TOKEN) + other.div_ceil(OTHER_CHARS_PER_TOKEN) + ids
}

/// Targets of reverted supersede edges that are open again — the restore
/// label `find` shows (PLAN-fael-selfheal-restore chunk 3). A target still
/// named by another active edge, or closed since, is not listed: the
/// `(superseded)` / `(closed)` mark wins there, and `doctor` judges the edge,
/// never this set.
pub fn restored(log: &Log) -> HashSet<&str> {
    let rev = reverted(log);
    let (hide_closed, hide_sup) = (closed(log), superseded(log));
    log.rows
        .iter()
        .filter(|r| rev.contains(r.id.as_str()))
        .filter_map(|r| r.supersedes.as_deref())
        .filter(|t| !hide_closed.contains(t) && !hide_sup.contains(t))
        .collect()
}

/// Per-row shortest unique id prefix (≥ 8), git-style: a row is only as long
/// as its nearest neighbour forces it, so one same-second pair no longer
/// widens every id in the log. Build once per render — lookups are a binary
/// search over the sorted ids.
pub struct Abbrev(Vec<String>);

/// The ids of `log`, ready to shorten — what `render` prints.
pub fn abbrev(log: &Log) -> Abbrev {
    let mut ids: Vec<String> = log.rows.iter().map(|r| r.id.clone()).collect();
    ids.sort_unstable();
    ids.dedup();
    Abbrev(ids)
}

impl Abbrev {
    /// Also keep `id` unique against a row not yet in the log (the one `add`
    /// is about to write, maybe in the same millisecond).
    pub fn with(mut self, id: &str) -> Self {
        if let Err(i) = self.0.binary_search_by(|x| x.as_str().cmp(id)) {
            self.0.insert(i, id.to_string());
        }
        self
    }

    /// `id` cut to its shortest unique prefix (≥ 8) — the one way to print
    /// an id a user can paste back into `--supersedes`/`close`: unique now,
    /// never hand-sliced.
    pub fn short<'a>(&self, id: &'a str) -> &'a str {
        let i = self
            .0
            .binary_search_by(|x| x.as_str().cmp(id))
            .unwrap_or_else(|i| i);
        let common = |o: Option<&String>| {
            o.filter(|o| o.as_str() != id).map_or(0, |o| {
                o.bytes()
                    .zip(id.bytes())
                    .take_while(|(a, b)| a == b)
                    .count()
                    + 1
            })
        };
        let prev = i.checked_sub(1).and_then(|p| self.0.get(p));
        let next = self
            .0
            .get(i)
            .filter(|x| x.as_str() != id)
            .or(self.0.get(i + 1));
        let w = common(prev).max(common(next)).max(8);
        id.get(..w).unwrap_or(id)
    }
}

/// What a paged list's cut line needs: the pre-page total, the rows skipped
/// before this page, and how to print the exact next call from the next
/// offset. CLI passes `|n| format!("fael find --kind issue --limit 2 --offset {n}")`
/// (same flags, new offset); MCP passes `|n| format!("offset={n}")`.
pub struct Cut<'a> {
    pub total: usize,
    pub offset: usize,
    pub next: &'a dyn Fn(usize) -> String,
}

/// One markdown line per row — `- [id] kind #key title → files` — stopping once `budget`
/// estimated tokens are used (the first row always shows). A last line counts what was cut.
pub fn render(log: &Log, rows: &[&Row], budget: usize) -> String {
    render_inner(log, rows, budget, false, None)
}

/// Paged `render`: the cut line prints the exact next call instead of
/// "narrow the filter", so the agent pages without guessing. `total`/`offset`
/// come from `page()`; the next offset is this page's offset plus the rows
/// actually shown (a budget cut shortens the page, the offset follows it).
pub fn render_page(log: &Log, rows: &[&Row], budget: usize, cut: Cut) -> String {
    render_inner(log, rows, budget, false, Some(cut))
}

/// The line shows the title (`Row::display_title`), never the body — bodies come
/// back via `render_full` (`find <id>`, `--full`).
pub fn render_full(log: &Log, rows: &[&Row], budget: usize) -> String {
    render_inner(log, rows, budget, true, None)
}

/// Paged `render_full` — same cut line as `render_page`.
pub fn render_full_page(log: &Log, rows: &[&Row], budget: usize, cut: Cut) -> String {
    render_inner(log, rows, budget, true, Some(cut))
}

fn render_inner(log: &Log, rows: &[&Row], budget: usize, full: bool, cut: Option<Cut>) -> String {
    let ab = abbrev(log);
    let (closed, successors, followers) = (closed(log), successors(log), followers(log));
    let restored = restored(log);
    // a list (never a body pull by id) folds each superseded row into its listed successor
    let folds = if full {
        Folds::default()
    } else {
        fold(rows, &successors)
    };
    let (day, now) = (super::revisit::today(), crate::now_ms() as i64);
    let notes = if full {
        close_notes(log)
    } else {
        HashMap::new()
    };
    let mut out = String::new();
    let mut used = 0;
    let mut cut_budget = false;
    // a shown title that hides part of its body — the agent is told how to read it
    let (mut hidden, mut skipped) = (false, 0);
    for (i, r) in rows.iter().enumerate() {
        if folds.hidden.contains(r.id.as_str()) {
            skipped += 1;
            continue;
        }
        let id = ab.short(&r.id);
        let open = !closed.contains(r.id.as_str()) && !successors.contains_key(r.id.as_str());
        let mark = &state_mark(log, r, &closed, &successors, &restored, &ab);
        let mark = &followed_by(mark, followers.get(r.id.as_str()), &ab);
        let mark = &folded(mark, folds.heads.get(r.id.as_str()), &ab);
        let key = r.key.as_ref().map(|k| format!(" #{k}")).unwrap_or_default();
        // `(from user, urgent 1, to: ploy, waiting: mdl lands, held @feat/x)` — whichever are set
        let route = [
            r.from_user().then(|| "from user".to_string()),
            r.from_report()
                .then(|| "from report, unchecked".to_string()),
            r.urgent_value().map(|u| format!("urgent {u}")),
            r.to_who().map(|t| format!("to: {t}")),
            super::revisit::row_waiting(r, &day)
                .then(|| format!("waiting: {}", r.revisit().unwrap_or_default().trim())),
            r.held().map(|h| format!("held @{h}")),
            (super::revisit::row_untouched(r, now).filter(|_| open))
                .map(|d| format!("untouched {d}d")),
        ];
        let route: Vec<String> = route.into_iter().flatten().collect();
        let route = if route.is_empty() {
            String::new()
        } else {
            format!(" ({})", route.join(", "))
        };
        let text = r.display_title();
        let line = format!(
            "- [{id}] {}{mark}{key} {text}{route} → {}\n",
            r.kind,
            r.files.join(", ")
        );
        // bodies read on demand only: the indented full text under its title line
        let line = if full {
            let body = r.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let why = notes
                .get(r.id.as_str())
                .map(|n| format!("  closed: {n}\n"))
                .unwrap_or_default();
            format!("{line}  {body}\n{why}")
        } else {
            line
        };
        used += est_tokens(&line);
        if i > 0 && used > budget {
            cut_budget = true;
            let shown = i;
            let rest = rows.len() - i;
            match &cut {
                Some(c) => out.push_str(&cut_line(
                    c.total.saturating_sub(c.offset + shown),
                    (c.next)(c.offset + shown),
                )),
                None => out.push_str(&format!(
                    "… +{rest} more over the {budget}-token budget — narrow the filter\n",
                )),
            }
            break;
        }
        hidden |= !full && text != r.text.split_whitespace().collect::<Vec<_>>().join(" ");
        out.push_str(&line);
    }
    // a `--limit` page ends before the matches do — same line shape, no budget involved
    if !cut_budget && let Some(c) = &cut {
        let rest = c.total.saturating_sub(c.offset + rows.len());
        if rest > 0 {
            out.push_str(&cut_line(rest, (c.next)(c.offset + rows.len())));
        }
    }
    cut.iter()
        .for_each(|c| total_header(&mut out, c.total, skipped));
    if hidden {
        out.push_str(
            "bodies: fael find <id> (MCP: find id=<id>) · every body: --full (MCP: full=true)\n",
        );
    }
    out
}

/// The state a list line names: superseded (naming its successor — a closed row a later one
/// supersedes, a repeat, still names that row), closed, restored, retired or dormant.
fn state_mark(
    log: &Log,
    r: &Row,
    closed: &HashSet<&str>,
    successors: &HashMap<&str, &str>,
    restored: &HashSet<&str>,
    ab: &Abbrev,
) -> String {
    if let Some(next) = successors.get(r.id.as_str()) {
        let closed = if closed.contains(r.id.as_str()) {
            "closed, "
        } else {
            ""
        };
        format!(" ({closed}superseded → {})", ab.short(next))
    } else if closed.contains(r.id.as_str()) {
        " (closed)".to_string()
    } else if restored.contains(r.id.as_str()) {
        " (restored)".to_string()
    } else if log.retired.contains(&r.id) {
        " (retired)".to_string()
    } else if log.dormant.contains(&r.id) {
        " (dormant)".to_string()
    } else {
        String::new()
    }
}

/// `mark` plus `(followed by …)` when later rows continue this one (`--follows`).
fn followed_by(mark: &str, by: Option<&Vec<&str>>, ab: &Abbrev) -> String {
    match by {
        Some(f) => {
            let ids: Vec<_> = f.iter().map(|x| ab.short(x)).collect();
            format!("{mark} (followed by {})", ids.join(", "))
        }
        None => mark.to_string(),
    }
}

/// `… +N more — next: <the exact next call>` — an agent pages without guessing.
fn cut_line(rest: usize, next: String) -> String {
    format!("… +{rest} more — next: {next}\n")
}

/// A partial page says the total on top — the cut line at the bottom is easy to miss.
/// Rows folded into a newer listed version count as shown.
fn total_header(out: &mut String, total: usize, folded: usize) {
    let shown = out.lines().filter(|l| l.starts_with("- [")).count() + folded;
    if total > shown {
        out.insert_str(0, &format!("{total} matches, showing {shown}\n"));
    }
}

/// Max title chars in an edit-push row: the agent skims titles, then pulls
/// the body by id (`fael find <id>`).
pub const PUSH_TITLE_CHARS: usize = 60;

/// The one-line push title: `display_title` collapsed to one line, cut at
/// `PUSH_TITLE_CHARS` (same truncation `hidden_titles` uses for its names).
pub fn push_title(r: &Row) -> String {
    let t: String = r
        .display_title()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(PUSH_TITLE_CHARS)
        .collect();
    t.trim_end_matches([' ', '…']).to_string()
}

/// One edit-push row: `- <kind>: <title60> (<short-id>)` plus only the
/// why-now suffix (the L1 tier that brought it here: same dir / same key).
/// No file list — the agent just opened the file, and the full list is one
/// `fael find <id>` away. Tier 0 (the file or its zone) carries no suffix.
pub fn push_line(log: &Log, r: &Row, tier: usize) -> String {
    let id = abbrev(log).short(&r.id);
    let why = match tier {
        1 => " · same dir",
        2 => " · same key",
        _ => "",
    };
    format!("- {}: {} ({id}){why}\n", r.kind, push_title(r))
}

/// The edit-push body: one `push_line` per row, stopping once `budget`
/// estimated tokens are used (the first row always shows). No cut line —
/// the caller names the cut in its header (`Selection::hidden`), so `find`
/// keeps its own cut line and `render` stays untouched.
pub fn render_push(log: &Log, rows: &[(&Row, usize)], budget: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for (i, (r, tier)) in rows.iter().enumerate() {
        let line = push_line(log, r, *tier);
        used += est_tokens(&line);
        if i > 0 && used > budget {
            break;
        }
        out.push_str(&line);
    }
    out
}
