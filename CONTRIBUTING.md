# Contributing to fael

Thanks for your interest in contributing!

## Development setup

```bash
git clone https://github.com/zecalis/fael.git
cd fael
cargo test --workspace
```

Rust 1.89 or newer. The workspace has two crates: `fael-core` (log format, find, rules — no git,
no cwd) and `fael` (CLI, MCP server, hooks, install). `fael-crew` (plans, chunks, board store, the
binary `fael` execs for `plan|chunk|board`) lives in its own private repo and talks to `fael` only through
its public contracts (CLI JSON, MCP, hooks); fael tests that need it do not build it here.

### Fast test loop

`cargo test` runs one test binary at a time. [nextest](https://nexte.st) runs them all in
parallel, one process per test. The suite is ~1500 tests that spawn the real binary and git, so
it is bound by CPU, not by any one test — about 30 s for the whole workspace on 12 cores, slower
when other worktrees build or test at the same time:

```bash
cargo install cargo-nextest --locked
cargo nextest run --workspace
```

While iterating, run only the suite or test you are touching (a few seconds):

```bash
cargo nextest run -p fael --test write            # one suite
cargo nextest run -p fael -E 'test(typo)'         # tests matching a name
```

Tests that spawn the binary pass `FAEL_STATE_DIR` to the child with `Command::env`, never
`std::env::set_var` — the env is process-global, so setting it forces every test in the
binary behind a lock and plain `cargo test` goes serial.

For a manual run, `FAEL_DIR=<scratch>` redirects the whole log (tree and journal) so a wrong
cwd cannot write into a shared `.fael`; `FAEL_STATE_DIR` only moves usage stats.

### Tests must build and run on Windows

CI runs the suite on Linux and macOS for every PR, and on Windows too once it lands on `main`
(Windows is best effort: its run takes the longest, so a Windows-only break shows on `main` and
the next PR fixes it; a PR that risks it runs Windows on demand, see AGENTS.md → Git). Two
rules:

- **No fake binaries on `PATH`.** A shell-script fake needs a shebang and `chmod`, and Windows
  `CreateProcess` never resolves a `.bat` fake off `PATH`. Stub an external tool through an env
  seam the code reads instead, the way `FAEL_GH_JSON` stands in for `gh`.
- **Unix-only APIs gate the whole test.** Anything from `std::os::unix` goes in a test marked
  `#[cfg(unix)]` (see `fael/tests/top/install.rs`). Do not gate single lines inside a shared test.

### A race test repeats itself

A test of two threads or processes racing (a claim, a first open, a migration) loses only on
some runs, so one pass before `push pr` proves little. Loop the rounds inside the test until one
run catches the race (`two_first_opens_migrate_once`: 30 rounds), and check it fails on the
code before the fix.

## Before submitting

The same checks CI runs:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
scripts/file-size.sh              # no .rs file over 400 lines
cargo test --workspace --locked
```

Also type-check for Windows, so a stray `std::os::unix` fails here instead of in CI.
It needs no MSVC linker and takes a few seconds. `--no-default-features` drops the
bundled SQLite: its C cannot be compiled for Windows from macOS or Linux, and the Rust
lints the same without it (CI's Windows job and the release build bundle it natively):

```bash
rustup target add x86_64-pc-windows-msvc   # once
cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc --no-default-features -- -D warnings
```

- **Conventional commits** — `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `ci:`, `chore:`
- **One concern per commit**
- Open the PR against `main` from your branch; merging is the maintainer's call

## Project rules

- **Hooks stay fast** — every hook is a process spawn on every tool call (under 10 ms on a repo with ~2,000 rows, `session-start` about 30 ms once per session — measured with `hyperfine -N`).
  Measure with `hyperfine` before and after anything that touches the hook path.
- **Hooks fail open** — `fael hook …` always exits 0 and never blocks an agent because fael itself broke.
- **The log format is a contract** — [docs/format.md](docs/format.md) is versioned; a change there is
  a spec change, not a refactor. `.fael/` holds shared project data only; per-machine runtime state
  lives in `~/.local/state/fael/`.
- **Rules live in core, clients live in adapters** — see [docs/architecture.md](docs/architecture.md).
  Adding a client touches only an adapter.
- **No abstraction for abstraction's sake** — no interface with one implementation, no scaffolding
  for a future that may not come.
- **Prefer std** — a new dependency needs a reason a few lines of code can't cover.

### New flags and commands

A new flag or command ships with three things (key product:cli-tiers):

1. the issue id it fixes,
2. the friction it cuts (`fael stats` `friction.by_command` — rejects, help reads, find-repeats where it happened),
3. the `fael stats` calls-per-command-and-flag line (`usage.by_flag`; text prints the top 8 with `since`) that will show its use — run it and quote the line in the PR.

A new workflow flag is born hidden: it parses but stays out of default help, and the skill or `fael chunk start` brief that sends the agent to it names it. Tier it under `product:cli-tiers-table` (`fael find --key product:cli-tiers-table`); removal follows the retire bar in `fael plan export cli-tiers --section 4` — link, never copy, either list. Put the flags in the `COMMANDS` table (`fael-core/src/help/commands.rs`) and the matching `docs/architecture.md` row (`docs_match_flags` holds them equal); default `fael --help` stays core-only, plus the one crew line when `fael-crew` is installed.

## File size: no god files

fael pushes memory **per file** — an agent that reads a small file gets the rows about that file
and nothing else. A 1 000-line file makes every read expensive and every pushed row vague. So:

- **400 lines per `.rs` file, 100 per function.** `scripts/file-size.sh` and clippy
  `too_many_lines` enforce both in CI — run them before a commit.
- **Past the limit, split `x.rs` into `x.rs` + `x/`** the way `fael-core/src/query/` is:
  `x.rs` stays a thin entry (`mod` + `pub use` + a doc line naming each child), the children are
  private. Public paths never change — callers and tests keep `fael_core::name`.
- **Tests with more than one file:** `tests/<suite>/main.rs` + siblings (see `fael-core/tests/spec/`),
  never `#[path]`. Shared helpers in `common.rs` next to `main.rs`.
- **After a split, move the memory with it:** `fael mv <old> <new>` for each new file that took over
  a topic the rows are about (one old path can point at several new ones). Git's rename detection
  only catches a whole-file move.
- The allowlist in `scripts/file-size.sh` is a ratchet: those files may shrink, never grow.
  Delete a line once the file is split; never raise a number to get a commit through.

## Releasing (maintainers)

```bash
scripts/release.sh          # 0.0.1 -> 0.0.2
scripts/release.sh minor    # 0.0.2 -> 0.1.0
```

It bumps `fael/Cargo.toml`, commits `release vX.Y.Z` on `main`, tags it and pushes. The tag runs
`.github/workflows/release.yml`, which builds every platform and publishes the GitHub Release, npm
`@zecalis/fael` and the Homebrew formula together.
