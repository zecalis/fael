# fael log format v1

One page, public. Any tool that follows it can read and write a fael log without fael.
Reference implementation: [`fael-core`](../fael-core/src).

## Layout

```
.fael/
  config.toml                  optional
  log/
    <writer>/
      2026-09.jsonl            add rows written in that month (UTC, from ts) — append-only
      2026-09.close.jsonl      close rows written in that month — append-only
      compact.<ULID>.jsonl     immutable (+ a `.close.jsonl` companion when closes name no row here)
    _import/<ULID>.jsonl       immutable (+ a `.close.jsonl` companion, same rule)
  quarantine/<file>.<ULID>.jsonl  lines `doctor --fix` removed — never re-read, never deleted
  cache/aliases.json             rename cache from `git log -M`, gitignored, rebuildable — never a source of truth; with `store = "local"` it sits in the worktree's own git dir (`.git/worktrees/<name>/fael/cache/`), since it depends on HEAD
  .lock                        not in git
```

- `<writer>` = `<slug of git user.name>-<first 4 hex of sha256(lowercase git user.email)>`, e.g. `delamind-3f9a`.
  Slug = lowercase ASCII letters and digits, anything else collapses to one `-`; empty → `anon`. No email → hash the hostname.
  The email is never written — only the hash. A writer id never starts with `_` or `.`.
- Files are UTF-8, LF, one JSON object per line.

## Rows

**Add row** — in `<writer>/<yyyy-mm>.jsonl`:

```json
{"v":1,"id":"01J8ZQ3K4M7N2P5R8T1V4X6Y9A","ts":"2026-09-25T10:00:00Z","by":"delamind-3f9a","kind":"decision","text":"…","files":["src/a.rs"],"key":"auth:session"}
```

| field | required | rule |
|---|---|---|
| `v` | yes | `1` |
| `id` | yes | writers emit a [ULID](https://github.com/ulid/spec); readers accept any unique string |
| `ts` | yes | RFC 3339 UTC, always with millis (`2026-09-25T10:00:00.123Z`) — recency compares run at ms precision, so a row filed just before a session start never reads as newer. Readers accept with or without millis. For humans — order comes from `id`, never `ts` |
| `by` | yes | writer id |
| `kind` | yes | `decision` · `issue` · `todo` · `note`, or a kind listed in `config.toml` `kinds = [...]`. `issue` = broken or likely to break; `todo` = work still to do that is not a defect, including a question waiting on someone (`to`). Both are open work: claimed, urgent, never dormant |
| `text` | yes | non-empty, written to stand alone |
| `files` | yes, ≥ 1 | stable references: repo-relative paths (`src/a.rs` — never `./`, `..`, absolute or `\`), or `scheme:ref` anchors (`issue:#12`, `doc:pricing`; scheme ≥ 2 chars `[a-z0-9+.-]` starting with a letter, ref non-empty and opaque) |
| `key` | no | `:`-separated segments of `[a-z0-9._-]+`, ≤ 64 chars, e.g. `auth:session:timeout` |
| `to` | no | who has to answer, e.g. `ploy` — stored lowercase; a row with `--to <who>` lists in full at the session start of that reader and nobody else's. When `<who>` is an agent client (`opencode`, `codex`, `claude`) every session of that client sees the urgent ones, then the newest, three at most, and a count of the rest |
| `from` | no | whose call the row records: `user` when the user said or decided it, `report` when it is a claim relayed from someone else's report and not checked against the code (`fael bump` drops it once checked); absent = the agent chose. Lists show `(from user)` / `(from report, unchecked)`; the edit ask over such a row tells the agent to ask the user before re-filing or closing it, and a row superseding it without `from: user` warns |
| `title` | no | ≤ ~15-word headline lists show; the body stays in `text` and is pulled by id (`find <id>`, `--full`) — set it when `text` tops ~60 words; rows without one list their first sentence (~20 words + `…`) |
| `urgent` | no | orderable number on issues and todos, lower = more urgent — absent = not urgent; `--urgent` files at the back |
| `revisit` | no | a date `YYYY-MM`/`YYYY-MM-DD` or free text (`mdl lands`) — a date ≤ today lists the row first at kickoff whatever its files; free text only counts; `find --kind issue` (or `todo`) lists a row whose revisit is free text or a date ahead after the ready ones, shown `(waiting: …)` |
| `supersedes` | no | id of an older row this one replaces |
| `follows` | no | full id of an earlier row this one continues without replacing it (`add --follows`); hides and closes nothing — the closed-earlier and open-duplicate recall skip that id, `find` marks the old row `(followed by …)` |
| `bumps` | no | on a bump event only (§Bump): the id of the row it moves |
| `held` | no | the branch working on an issue or todo, set by `fael claim` and carried through later bumps — a claim is race-safe (one winner per clone) but gates only the claim, never an edit; `find` shows `(held @<branch>)` |
| `fh` | no | file hashes at write time: an object mapping each real file in `files` to the first 12 hex of its git blob id (`sha1("blob <len>\0" + bytes)`), with CRLF read as LF in a text file so the same file hashes the same on a CRLF checkout and an LF one; a binary file (a NUL in its first 8000 bytes) is hashed raw. The file is streamed in 64 KiB chunks, never read whole. It equals `git hash-object` when the repo stores LF and the file has no lone `\r` and no NUL past byte 8000 (git's own CRLF rule reads either as binary and leaves the file as is; fael normalises it — both sides of a comparison use the same rule, so it never reads as a change). Files are capped at 8 per row and 16 MiB each, in `files` order; anchors, globs, directories and missing files get no key, silently; a real file left out for size, an unreadable one or one past the 8th is named in one info line in the `add`/`bump` receipt (`fael: not stamped (no file-hash verdict at push): <path> (over 16 MiB), …`) — never a reject, and the row is still filed. `fael add` and `fael bump` restamp it; `fael claim` carries the old map forward — neither is a check. It lets fael tell "this file changed since the row was written" without a git spawn (`docs/architecture.md`) |
| `client` `model` `session` `branch` `sha` `shown` | no | filled in by tools, never by the agent · `session` is the hook session id that filed the row (the transcript UUID, never a path), absent outside a hook session · `shown` is on a retire row — a close, a bump event, a superseder — the sorted unique sources (`held`, `done`) whose line named its target in the writer's session: the captured fact of why it was handled, never a time window or a guess (`docs/architecture.md` §Row state) · `sha` (short HEAD when the row was written) is also the tip that proves a note retired once its branch is deleted after a squash merge (`docs/architecture.md` §Row state); a row without it simply stays live |

**Close row** — in `<writer>/<yyyy-mm>.close.jsonl`. Any kind can be closed; a close never edits the row.

```json
{"v":1,"id":"01J9…","ts":"…","by":"delamind-3f9a","ref":"01J8ZQ…","text":"fixed in 4139925"}
```

**Compact files** carry the close inside the row instead: `"closed":{"id","ts","by","text"}`.

**Alias row** — in `<writer>/<yyyy-mm>.jsonl` (what `fael mv <old> <new>` appends when git
can't see a move: anchors, uncommitted rewrites, repos without git):

```json
{"v":1,"id":"01J8…","ts":"…","by":"delamind-3f9a","text":"doc:pricing → doc:pricing-2027","moved":{"from":"doc:pricing","to":"doc:pricing-2027"}}
```

Carries no `kind` and no `files` — it only says "what was `from` is now `to`". Readers that
don't know `moved` must skip the row entirely (never show it, never count it as a legacy
row without `files`); readers that do expand queries through it like a git rename. Never
edited or deleted — a wrong alias is fixed by moving back, not by rewriting.

### Plan keys

Planning rides the existing `key` and `files` fields — no new field, no format bump:

- `plan:<name>` — the anchor a `PLAN-<name>.md` path widens a kickoff filter to (plan name
  lowercased; see `plan_anchor`). A decision or issue also lists the real code files it is
  about; a handoff note lists only the anchor and the PLAN path, so reading code never
  re-pushes it.
- `plan:<name>:handoff` — the plan's handoff note. One key per plan: each chunk's note
  supersedes the last by self-heal identity (same key and writer; a note or a todo, one slot —
  a todo-involved replace also needs the same branch). A chunk run in
  parallel with another open chunk of the same plan (another worktree) writes its note under
  `plan:<name>:chunk-<n>` instead — on the shared key it would supersede the other's handoff.
- `plan:<name>:chunk-<n>` — a row about chunk `n`, the chunk it was filed in. The `n` is a
  plain number.

A note under `:handoff` or `:chunk-<n>`, or filed on a branch, is *retired* — hidden like a closed row, shown `(retired)` under `find --all` — once `fael chunk done` ended the chunk it was filed in or git proves its branch merged (`docs/architecture.md` §Row state). Derived on read from `runs.jsonl` and git; no row, field or close is written.

These are a **ledger convention**, not fael semantics: fael stores and matches them like any
other anchor or key, and never infers from them which plan a session is inside — a session's
intent is not a fact the shared log can answer. The agent that knows the plan asks for
its rows itself (`fael find --key 'plan:<name>:*'`, `fael kickoff PLAN-<name>.md`).

### Hand-off body

`fael handoff save` appends up to two sections to the row's `text`; no new field, no format bump. An empty one is left out.

```text
<text>

START:
- remove the finished worktree /path (branch x)

ATTACHED 01J8ZQ3K4MNPQRSTVWXYZ01234:
- screen shot.png
```

A reader takes only the trailing sections (`ATTACHED` last, `START` before it), so the same headers inside the text stay text. The bundle id is a folder under `<git-common-dir>/fael/handoff/`: a reader uses it only when it is a ULID and every name is a bare file name, else it ignores the section. Attached files are not part of the log and do not travel by sync or import.

### Label

A row is labelled in three layers, each with one job (decision key `format:label`):

| Layer | Job | Shape |
|---|---|---|
| `files` | where: binds and pushes the row | exact paths or anchors, the same for every agent |
| `key` | which: supersede, close and find by name | a proper name, not a category; reuse rate is no quality score |
| close text | what was learned | core `cause → fix`; tried and guard are optional |

The close text is the agent's own words, stored as written: fael never edits or
completes it. An issue closed with no `<cause> → <fix>` — or with neither a
guard nor a don't-because — rejects before the write (`--force` files it as
is); todos, notes and decisions owe nothing. An issue that was no bug owes a cite
instead: the decision that answered it (id or key, filed after the issue), or
`duplicate of <id>` naming another issue. The cited row must exist in the log. `close_shape()` (`fael-core/src/shape.rs`)
reads its form, never its meaning:

- **Code spans** — markdown's: a run of n backticks opens a span that the next run of
  exactly n closes, so a double-backtick span may hold a backtick. A run nothing closes is
  plain text. Spans are cut before the arrow is looked for. `fael doctor` and the edit's
  check line read backticked paths by the same rule (`code_spans`).
- **core** — the first `→` or `->` by position (never `=>`) outside a code span, with text
  on both sides once spans are cut; blanks and stray backticks are no text. `because … so …`
  without an arrow is not core, on purpose.
- **guard** — a backticked path holding a `/`, read off the whole text (code spans
  included), or a bare `<dir>/<file>.<ext>` between the word `guard` and the `;` that
  ends its clause — a double-quoted shell string eats the backticks; the check
  `closed_with_check` counts. A root file (`` `Cargo.toml` ``) or a
  command with no `/` (`` `cargo test` ``) is no guard; a span holding a `/` is one, a
  command too. No guard is no fault: some fixes have no one file to guard them.
- **tried** — not checked.
- **fix link** — not the close's job: the fix commit's message cites `(fael:<id>)`, the id
  `add` printed or the ≥ 8-char prefix fael lists. A squash or rebase keeps that token and
  rewrites every sha, so the taught close asks for no sha and ends on an optional `(#N)`
  (decision key `plan:fael-fix-evidence:citation`). The template every channel teaches is
  `CLOSE_TEMPLATE`: ``<cause> → <fix>; guard `<test path>` or don't <X> because <Y>; tried <what failed>[; (#N)]``.
- **fix reached main** (`cites_fix`, read by `fael stats`): a close
  written at or after `FIX_CUTOFF_MS` (2026-10-10T03:59:25Z, v0.40.1) counts only when a
  commit on main holds the exact token `(fael:<prefix>)` — 8–26 ULID characters that start
  this issue's id and no other row's (a prefix two rows share is rejected, never the first)
  — or holds a `(#N)` token the close names. A sha in the close is never evidence; a bare id
  in a message is no citation. Main is HEAD and `origin/HEAD` as the local refs stand (HEAD
  alone when `origin/HEAD` is unset; nothing fetched); no readable ref is unknown, and the
  close is not carried. An older close keeps its rule: a sha or `(#N)` named, the sha found
  on main by ancestry, its subject, or the id. A found reference proves the link, not the fix.

`fael stats` no longer counts the form (the `experience.label` measure went in stats schema 5);
`close_shape()` stays as the table below, run by its tests.

| Close text | core | guard |
|---|---|---|
| `` stale cache → invalidate on mtime; tried ttl; guard `fael-core/tests/query/stale.rs` `` | ✓ | ✓ |
| `config cached stale -> invalidate on mtime` | ✓ | ✗ |
| `a → b → c` (right side is `b → c`) | ✓ | ✗ |
| `→ fixed it` · `cause →` · ``cause → ` `` (stray backtick) | ✗ | ✗ |
| `` renamed `a -> b` in the doc `` · `` `a → b` -> c `` | ✗ | ✗ |
| `` cause → fix `src/a.rs `` (unpaired backtick) | ✓ | ✗ |
| `` example `src/a.rs` only `` | ✗ | ✓ |
| `cause → fix; guard web/a.test.ts` | ✓ | ✓ |
| `cause in src/a.rs → fix` | ✓ | ✗ |
| `fixed in a1b2c3d` | ✗ | ✗ |

## Writers

**Write contract ≠ read contract.** Writers v1 must follow every rule below; readers must accept anything
that parses (§Readers) — including legacy rows without `files` and rows from newer versions.

A writer must reject a row before writing it when: `files` is empty or not repo-relative · `kind` is not allowed ·
`key` breaks the pattern · the serialised line is over 10 KiB, or 64 KiB for a hand-off (`key` ends `:handoff`) (bytes, not counting `fh`) · it looks like a secret.

To append:
1. take an exclusive lock on `.fael/.lock`
2. refuse if the target month file is ≥ 50 MiB (compact first)
3. if the file does not end in `\n`, prepend `\n` (seals a torn line off)
4. write the whole line plus `\n` in one write
5. release the lock

A line counts as written only once its `\n` is. There is no fsync — git is the durability layer.
Only files nobody appends to any more (past months, compact, `_import`) are ever rewritten, and only with tmp-then-rename.

## Readers

Reading never fails. Take no lock; for every `*.jsonl` under `log/`:

- strip a BOM, accept CRLF, replace invalid UTF-8
- ignore the text after the last `\n` (a write in progress or a torn write)
- skip blank lines and merge-conflict markers (`<<<<<<<` `=======` `|||||||` `>>>>>>>`) — keep the rows on both sides
- skip a line that isn't a JSON object, or whose known fields have the wrong type, and report `file:line`
- **keep every field and kind you don't know**, and write them back unchanged — readers are forward-compatible and lossless
- skip a row with a `moved` object you don't understand — it's an alias carrier, not a result
- a row with no `kind` and no `files` is a carrier, never a result — it moves
  no finding and holds no topic, so lists show nothing for it and counts skip
  it. A legacy row without `files` still carries a `kind` and stays a result;
  close rows ride the `.close.jsonl` stream, not the row stream, and still
  hide the rows they name
- drop duplicate `id`s, keeping the first in path order (a union merge duplicates lines)
- a row without `files` (legacy) is valid to read
- compare `files` after turning `\` into `/` and dropping a leading `./` — legacy rows were not normalised

A row is hidden by default when a close row's `ref` names it, it has a `closed` field, or another row `supersedes` it — minus the edges a restore row reverted (see below).

Closing a row that supersedes others also closes the rows it names — one close row per version. Each is a plain close row, so an older reader hides the whole chain exactly as this rule says; the marker itself is never erased.

## Restore

`fael restore` reverts one supersede edge without rewriting anything: it appends a restore event row carrying `restores` (the superseding row's id — one row supersedes at most one row, so the superseder names the edge), no `kind`, no `files`, and a text naming both ends in full (`<B> restored — supersede by <A> reverted`). Readers hide `superseded()` = all supersede edges minus the reverted ones, so the restored row opens again unless another still-active edge names it. Restoring an already-open row, or an already-reverted edge, writes nothing. After a restore both ends are open at once — the next `add` re-runs the self-heal policy over both, so a same-kind add on their key holds until an agent picks one with `--supersedes`; it never silently re-hides the restored row. The restore is also the rule's label: `doctor` reports per-`decision_source` precision over labeled edges only — edges never restored are not counted, re-adds the healer files alone never label, and pre-verdict edges (no `decision_source`) are skipped. A re-opened row lists with a `(restored)` mark until another edge hides it or it closes.

No `v` bump — the degrade is intended, in two layers. Readers at or after the carrier rule above never list the restore row at all (a carrier, never a result). Readers older than that do list it, but its text reads as information, not garbage; and they keep hiding the restored row (over-hide) until upgraded — a bump could not teach them the subtraction anyway.

## Bump

`fael bump` and `fael claim` move an open row without a new version: they append a bump event row carrying `bumps` (the row's id, which stays its id), no `kind`, no `files`, a text naming the row in full (`<id> bumped`), and a snapshot of the moved fields — `to`, `urgent`, `revisit`, `held`, `fh` (absent = cleared) — plus the writer's `sha`/`branch`/`session` stamp and the retire `shown` (both inert to the fold). Readers fold events onto their rows in id order, the newest winning: those fields, `ts`, and `sha` when the event has one, come from the event; `id`, `by`, `session`, `branch`, text and files stay the row's — a bump from another branch never ties the row to that branch's merge. A bump never changes text or files — new content is a new row with `supersedes`. An event naming no known row is ignored. Raw readers that copy rows elsewhere (compact, a transport) carry the events as rows and must not fold, so a row never travels with another writer's fields under its id. Bumps written before this rule are supersede versions and keep reading that way.

No `v` bump, the same degrade as restore: readers at or after the carrier rule skip the event and show the row as last written (old routing, old `fh`); older readers list the event's text as information.

## Row state

Derived, never written. A reader that checks files may call an open decision or note *dormant* when its `fh` map is non-empty and every stamped file exists and hashes differently now; a bare bump (new `fh`) revives it. Missing, unreadable or unstamped files mean unknown, so the row stays live; a row keyed `*:handoff` is never dormant. Readers without disk access ignore this.

## Machine JSON (frozen ledger/1, contract 5d)

`fael find --json` prints one JSON object per line: the row object above plus
two derived fields, computed by the same rule the lists use — never recomputed
by the reader. `fh` and `sha` are transport metadata: readers must ignore them.

```json
{"v":1,"id":"01J8ZQ3K4M7N2P5R8T1V4X6Y9A","ts":"2026-09-25T10:00:00.123Z","by":"delamind-3f9a","kind":"decision","text":"…","files":["src/a.rs"],"key":"auth:session","state":"closed","closed_why":"stale cache → invalidate on mtime (a1b2c3d)"}
```

| field | rule |
|---|---|
| `state` | `open` · `closed` · `dormant` · `superseded`, in the list's precedence: a superseded row reads `superseded` even when also closed, a retired note reads `dormant` (retired is crew-local chunk state, never a ledger state) |
| `closed_why` | the `closed: <text> (<sha>)` note `--full` shows, or `null` when the row is not closed. Non-null is the closed signal whatever `state` says: a superseded row that was also closed reads `superseded` with its note |

`state` and `closed_why` are derived and always win: a row carrying either key as an unknown field is overwritten.

Two more envelopes crew reads instead of parsing prose: `fael held start|done --json`
prints exactly `{v:1, text, warnings[], gate:{refused, unclosed[]}}` — the human
text, the unlinked-issue warn lines beside it, and the done-gate verdict a caller
branches on (a refusal keeps exit 1, with empty `text` and `warnings` — the
verdict lives in `gate`). Each `warnings[]` element is one whole entry — a
`warn:` line, a `- <id> …` link line, or one `+N more: …` cap line — never the
list header or a blank. A call that fails before any verdict (bad stdin, no
repo) prints the same object plus an `error` string and exits 2, so exit 1 always
means the gate; `fael version --json` (hidden, never in
default help) prints `{fael, contracts:{work:1, runs:1, ledger:1, held:1}}`.

## Versioning

`v` is per row, not per repo — one log holds rows of every version, written by old and new CLIs side by side.

- **Log rows are never migrated.** No tool rewrites a written row to a newer `v`: the log is append-only,
  in git, union-merged across branches, and teammates on an older CLI keep writing their version.
  A reader that knows `v2` reads a `v1` row by upcasting it in memory.
- **Adding an optional field is not a bump.** Old readers keep it (§Readers) — `to` and `urgent` came this way.
- **Bump `v` only when an old reader would misread a row**: a field changes meaning or type, or a required field
  is renamed or removed. A new `v` must say how to upcast every older one.
- **Cache files carry their own `v`** and are rebuilt, never migrated: a reader that sees a cache `v` it doesn't
  know deletes the cache and rebuilds it from the log and git.
