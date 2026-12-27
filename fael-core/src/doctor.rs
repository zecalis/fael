//! `fael doctor [--fix]` — self-healing per SPEC §11.
//!
//! Reading never fails and `doctor` without `--fix` only reports (exit 1 when
//! an `Error` is present, so CI can gate on it). `--fix` repairs what it can —
//! broken lines and torn tails move to `.fael/quarantine/` (never deleted),
//! conflict markers are stripped, encoding is normalised — every repair through tmp + rename under the
//! `.fael/.lock`. What `--fix` cannot repair (duplicates → `compact`; legacy
//! rows without `files` → never invent files) stays report-only.
//!
//! Thin entry only — the report types live here, the verbs in `doctor/`:
//! `scan` (read-only check), `fix` (repairs under the lock) and `precision`
//! (per-rule self-heal precision from restore labels, over a `Log`).
//!
//! Tiers: content damage (`Broken`, `Torn`, `Conflict`, `Encoding`) is repaired
//! by `fix` (bytes move to `quarantine/`, never deleted). Mechanical row state
//! — a `[Superseded]` chain whose head is already closed, `[Gone]` rows whose
//! files exist nowhere — is closed by the binary adapter (`doctor --fix`
//! applies each problem's `closes`, force, through the same identity rule as
//! `fael close`). Everything else is report-only: the problem names its full
//! ids and the ready `fael close` command, and the adapter never touches it
//! (ambiguous dupes are never canon-picked, `Unstamped`/`NoVerdict` never
//! auto-bumped, torn storage never repaired by guessing).

mod fix;
mod precision;
mod scan;

use std::path::PathBuf;

pub use fix::{current_month, fix};
pub use precision::precision;
pub use scan::scan;

/// Only `Error` fails `doctor`; `Info` is reported and never fails `--fix`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Severity {
    Error,
    Info,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Broken,
    Torn,
    Conflict,
    Duplicate,
    Encoding,
    NoFiles,
    MultiFael,
    NoLog,
    /// rows live in the clone's journal, not the tree
    Local,
    Future,
    Oversize,
    /// open rows whose files all no longer exist — they never push again
    Gone,
    /// open rows that still name a file that no longer exists — they push,
    /// but likely describe the repo as it was
    PartGone,
    /// open rows whose text names a backticked path with no file behind it —
    /// a dead pointer the next reader follows (`files[]` rot stays Gone's)
    Stale,
    /// rows hidden only by a `supersedes` marker whose newest version is
    /// already closed — the trap a pre-chain-close binary leaves when it closes
    /// the newest version alone: the old versions stay hidden with no close row
    /// and no command reached them. Closing the newest version now closes the
    /// chain, so this reports legacy rows; `fael close <id>` on each repairs
    /// them (the relaxed guard lets it through once the head is closed).
    Superseded,
    /// open rows — or close reasons — whose text cites an id-shaped token
    /// with no row behind it: a dead citation the next reader takes as
    /// confirmation (`files[]` rot stays Gone's, backticked paths stay
    /// Stale's; ambiguous prefixes resolve, so they never count)
    Phantom,
    /// open rows filed on a branch whose PR was closed without merge — the
    /// work likely died with the branch; judged by the `gh` CLI in `doctor`,
    /// never in core (core never spawns processes)
    Orphan,
    /// local branches whose PR already merged but still exist — found by the
    /// other session's branch the hard way (row-hygiene chunk 9); judged by
    /// `gh` in `doctor`, never in core
    Merged,
    /// open rows chunk 3 would have warned about at add time (no key, several
    /// topics, or long text) — the agent skipped the warning, so `doctor`
    /// repeats it (row-hygiene chunk 10); judged by `fat_reasons`, never new logic
    Fat,
    /// open notes filed on a branch whose PR merged after the row was born —
    /// the work landed, so the note is stale (durable-log chunk 2); judged by
    /// branch name (squash/​rebase drop the sha), never by sha. The row's birth
    /// comes from its ULID time, the merge time from `mergedAt`.
    Shipped,
    /// like `Shipped` but the merge time is unknown (only `git branch
    /// --merged` says the branch landed, no `mergedAt`) — shown as
    /// `[Shipped?]` so the reader confirms before closing.
    ShippedMaybe,
    /// open notes on a landed branch that do not read as a status of the work
    /// (a standing rule, a fact, a half-done note) — listed so the reader
    /// decides, never `--fix` closed (issue 01M4164E). Judged by the note's
    /// opening in `maintain/status.rs`, never a guess past what it says.
    ShippedKept,
    /// `gh` was unavailable, so the `gh`-based checks (`[Merged]`, `[Shipped]`,
    /// `[Orphan]`) were skipped — the silence is unknown, never clean.
    /// Info-only, judged in `doctor` (which owns the `gh` call; core spawns
    /// no processes).
    GhOffline,
    /// open rows with a letter outside every accepted `[lang] rows` script —
    /// the add-time warning the agent skipped, repeated here so one translate
    /// batch can supersede them all (PLAN-fael-languages chunk 2); judged by
    /// `lang::row_language_check`, never new logic
    NotEnglish,
    /// open rows whose files took many commits after the row was written —
    /// the code moved on, so the row may restate or contradict it; counted
    /// by `git log` in `doctor`, never in core (core never spawns processes)
    Drifted,
    /// open rows that name a real file over the edit push's size cap — the
    /// push never compares it, so it never says whether the file changed since
    /// the row was written and the generic hint stands; `fael add` still
    /// stamps up to 16 MiB. Judged by `metadata()` in `doctor`, never in core;
    /// info-only and never `--fix`ed.
    NoVerdict,
    /// open rows with no `fh` that name a real file the push could compare —
    /// written before file hashes, or before the path existed — so push has
    /// no stamp and never gives them a verdict; a bare `fael bump <id>`
    /// restamps from disk. Judged by `metadata()` in `doctor`, never in core;
    /// info-only and never `--fix`ed (a bump asserts "still true", a human's
    /// call).
    Unstamped,
    /// open `from: user` decisions that went dormant unjudged — said only at an edit of their file, so
    /// doctor hands them back for the user's verdict. Judged from the stamps in `doctor`,
    /// never in core; never `--fix`ed (the user's call).
    OwnerDormant,
    /// a `.fael/shared` path with no `merge` attribute, or a line scope would
    /// reject — `doctor` suggests the `.gitattributes` line, never writes it
    /// (PLAN-fael-parallel shared-files); info-only, judged by `git check-attr`
    Shared,
    /// per-rule self-heal precision from restore labels
    /// (PLAN-fael-selfheal-restore chunk 3): a `restores` row labels the edge
    /// it reverts as wrong, an explicit re-supersede after it as right;
    /// re-adds the healer files alone never label, edges never restored are
    /// not counted, pre-verdict edges (no `decision_source`) are skipped.
    /// Info-only, shown only when at least one label lands.
    Precision,
    /// client wiring (hooks, plugin, skill) behind this binary — `fael install`
    /// would still change something, so a hook that shipped later (the sub-agent
    /// stop) stays off until `fael upgrade`; judged by the install
    /// dry pass in `doctor`, never in core (core never reads client configs).
    /// Info-only: it is machine state, not the repo's log.
    Wiring,
    /// a row (open or closed) whose serialised line trips `validate::secret`
    /// — the ingress checks (add, import) prevent this, so what
    /// lands here predates them or was hand-edited in. Detect-only by design:
    /// never `--fix`ed, the owner rotates the token and then `fael purge`s the
    /// row. Names the label and location, never the token.
    Secret,
}

#[derive(Debug, Clone)]
pub struct Problem {
    pub kind: Kind,
    pub severity: Severity,
    /// true when `--fix` repairs this (everything else is report-only).
    pub fixable: bool,
    /// The log file this is about, when there is one — `--fix` groups
    /// content repairs by it instead of parsing `detail`.
    pub file: Option<PathBuf>,
    pub detail: String,
    /// Full row ids this problem is about, in the same order as the examples
    /// in `detail` — empty when the problem is not about rows. `--json`
    /// prints them so a cleanup agent can act (`fael close <id>`) without
    /// re-deriving the detector outside fael (01M3M2ZV).
    pub ids: Vec<String>,
    /// `--fix` close actions for the adapter: `(row id, close text)`. Only the
    /// mechanically provable tiers fill this — confirmed `[Shipped]` notes,
    /// stuck `[Superseded]` chains, `[Gone]` rows — and core never closes a
    /// row itself (the adapter owns the `gh` evidence and the write path).
    /// A problem with close actions is by definition `fixable` (the adapter
    /// applies them), and its `ids` are the rows being closed.
    pub closes: Vec<(String, String)>,
    /// Example entries past the `SHOWN` cap, in the shape `detail` shows them.
    /// Text mode names the command that prints them; `--json` folds them into
    /// `detail`, so no kind lists five and hides the rest.
    pub more: Vec<String>,
}

/// How many example entries a kind's line shows before it points at `--json`.
pub const SHOWN: usize = 5;

/// The first `SHOWN` of `items` and the rest — a builder prints the first
/// into `detail` and hands the rest to `Problem::with_more`.
pub fn split_shown(mut items: Vec<String>) -> (Vec<String>, Vec<String>) {
    let rest = items.split_off(items.len().min(SHOWN));
    (items, rest)
}

impl Problem {
    fn error(kind: Kind, fixable: bool, file: Option<PathBuf>, detail: String) -> Problem {
        Problem {
            kind,
            severity: Severity::Error,
            fixable,
            file,
            detail,
            ids: vec![],
            closes: vec![],
            more: vec![],
        }
    }

    pub fn info(kind: Kind, detail: String) -> Problem {
        Problem {
            kind,
            severity: Severity::Info,
            fixable: false,
            file: None,
            detail,
            ids: vec![],
            closes: vec![],
            more: vec![],
        }
    }

    /// Attach the example entries `detail` left out (see `split_shown`).
    pub fn with_more(mut self, more: Vec<String>) -> Problem {
        self.more = more;
        self
    }

    /// Attach the full row ids `detail` only sketches (`--json` prints them).
    pub fn with_ids(mut self, ids: Vec<String>) -> Problem {
        self.ids = ids;
        self
    }

    /// Attach the mechanical close actions `--fix` may take (`[Shipped]`).
    /// A problem with close actions is by definition `fixable` (the adapter
    /// applies them), and its `ids` are the rows being closed.
    pub fn with_closes(mut self, closes: Vec<(String, String)>) -> Problem {
        self.fixable = !closes.is_empty();
        self.ids = closes.iter().map(|(id, _)| id.clone()).collect();
        self.closes = closes;
        self
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub problems: Vec<Problem>,
}

impl Report {
    /// Anything that fails `doctor` (exit 1) — and what `--fix` must clear.
    pub fn errors(&self) -> impl Iterator<Item = &Problem> {
        self.problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
    }
}
