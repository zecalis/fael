//! The COMMANDS table, split out of help.rs at the 400-line ratchet.

/// One row per command: name, the one-line summary the full usage lists,
/// and the section `fael <cmd> --help` prints (synopsis, then notes). The
/// only copy — the command list and each section both come from here, and
/// `docs_match_flags` holds docs/architecture.md to the same flags.
pub(super) const COMMANDS: &[(&str, &str, &str)] = &[
    (
        "add",
        "write a row",
        "fael add <kind> \"<text>\" [--title t] [--files a,b] [--key k] [--to who] [--from user|report] [--revisit date|text] [--urgent] [--supersedes id [--replace old --with new, no <text>]] [--follows id] [--then \"<still to do>\"] [--force] [--dry-run] [--json]
    (chat in any language; write rows in English; file each in the same message as your next tool call, never alone;
     no --files = the files this session edited, as the edit hook recorded;
     --title = the ≤15-word headline lists show, the body is pulled by id — give one to any
     text longer than a sentence (past 60 words or 400 chars the add is rejected without it);
     --from user = the user said or decided it (omit when you chose): lists say (from user),
     and a later agent asks the user before re-filing or closing it;
     --from report = relayed from someone else's report, not checked against the code:
     lists say (from report, unchecked), `fael bump <id>` drops it once you checked it;
     --follows id = this row continues an earlier one with a different scope (a measured result,
     then the next piece): nothing is replaced or closed, the closed-earlier/open-duplicate
     recall stays silent for that id, `find` shows (followed by …);
     --then \"<text>\" files, with this row, an issue that follows it (same files, key) — a result
     as a note, the part still to do as the issue; not --supersedes (that one means the same bug);
     --replace old --with new re-files the --supersedes row with that one passage changed
     (no text; files, key, title and from carry over; old must occur in the body exactly once);
     --to who routes an issue: it lists as (to: who) in find, is handed
     over at the session start of whoever's git user.name is `who` (lowercased),
     or of every session of the agent client named `who` (opencode, codex,
     claude); fael next claims yours first. The receipt prints the line to paste to them and,
     for a client, the headless command that starts it on the row (printed, never run);
     key it `<topic>:handoff` and `fael stats` counts it when picked up (saving again as a note or
     todo from the same branch replaces yours); the receiver closes it
     with how it went (fael close <id> \"...\") and the sender reads that on fael find --all;
     working an open issue? fael claim <id> first — others then see (held @<branch>), never a lock;
     a topic list (; / ·), a long text with no --title, or a plan key off the handoff
     convention (plan:<name>:handoff; chunk-<n> only for a chunk run in parallel) is
     rejected before the write — the reject ends with the `try` call that passes;
     --force files it as is, or a path that looks like a typo;
     --dry-run prints the verdict and the row the real add would write, writing nothing;
     a repeat on these files or key, \"Supersedes <id>\" in the text, and the
     only key on these files are filled in for you;
     text mode prints `<id> → <path>` on stdout first (the first word is the id,
     never `added`); warns go to stderr `warn:`-prefixed, so a combined stream
     still separates the receipt from its notes; --json keeps stdout one JSON row;
     batch: fael add --json - < rows.json (a JSON array; a bad row reports alone, the rest save);
     text that starts with - goes after --: fael add note --files a.rs -- \"-h\")",
    ),
    (
        "close",
        "close a row",
        "fael close (<id> | --key <key>) \"<why>\" [--force]
    (an exact id or unique prefix names the row; closing twice is rejected;
     --key closes the one open row on that key, and lists them if there are several;
     an issue's reason needs <cause> → <fix> plus guard `<test>` or don't <X> because <Y> (needs the word \"because\");
     a question or a repeat cites the row that settled it instead: decision <id> (filed since) or duplicate of <id> — the reject ends with the `try` call; or pass --force;
     see docs/format.md §Label for the shape table)",
    ),
    (
        "bump",
        "still true after its files changed (restamps)",
        "fael bump <id> [<id>...] [--why text]
    (same id, text and files — one bump event per id; text and files never change through bump; several ids ride one call bare)
    on a decision or note whose files changed a bump is the 'still true' verdict: it restamps from disk and needs --why \"still holds: <file> <what>\" (or \"unrelated edit\"), kept in the bump event",
    ),
    (
        "claim",
        "mark an open issue or todo held by this branch",
        "fael claim <id> [--force]
    (an open issue or todo then shows (held @<branch>) so another agent picks
     something else; two agents racing for one issue: the first wins, the
     second is told who holds it — --force takes it over, and so does a hold
     whose branch no longer exists; it gates the claim, never your edits;
     closing the issue ends it)",
    ),
    (
        "handoff",
        "hand work to a fresh session with one paste line",
        "fael handoff <save|start> [args] [--title t] [--files a,b] [--attach path] [--start step] [--json]
    (fael handoff save <topic> \"<text>\" --title \"<t>\" files a todo keyed <topic>:handoff, as `add` does, and prints
     one line to paste into a fresh session of any agent with a shell;
     --attach copies a file beside the journal (repeat it; 50 MB in all; this machine only);
     --start adds a step the next session does first (repeat it);
     fael handoff start [topic|id] prints the hand-off: its START steps, text and attached paths;
     fael never runs a step)",
    ),
    (
        "next",
        "claim the best free issue or todo and print it",
        "fael next
    (open, not waiting, routed to nobody or to you, not held by a live branch;
     yours first, then urgent, then newest; an issue routed to someone else or
     to an agent client (--to opencode), or a hand-off filed on another branch: fael claim <id>)",
    ),
    (
        "find",
        "search rows",
        "fael find [text|id ...] [--files a,b] [--key glob] [--kind k] [--since yyyy-mm[-dd]] [--all] [--full] [--limit N] [--offset M] [--text query]
     (an exact id or unique prefix pulls that row's body — and, if it is closed,
      why: `closed: <text> (<sha>)`; several ids print every body in one call,
      a bad id reports alone and the exit is 1; several words with no id are
      one text query; an id-shaped query is never a text search — it rejects
      when no row owns it, naming the chunk or other repo that owns it and
      the rows that only mention it; --text forces a text search;
      an id counts as verified only after fael find printed it as - [<id>] —
      never type one from memory;
      --full shows every body — a first page of one or two rows (no --limit)
      shows them anyway when they fit find_tokens; several ids stop at the same
      budget and the cut line names the ids left; its cut line asks for the
      rest in one call;
      an empty search counts each word, --files and filter on its own, so the
      one that matched nothing shows;
      --kind issue lists issues ready to work first, (waiting: …) ones last;
      text finds rows holding every word, in any order (literal AND, not regex -
      a query with regex metachars prints a hint suggesting --key glob or two finds); on a busy file add
      one: fael find --files src/a.rs \"timeout\"; --key globs: --key 'feature:*' (a bare key also matches its k:* children);
     a cut list prints the exact next call — rerun it with the new --offset)",
    ),
    (
        "gate-broken",
        "file a broken-main gate failure once, keyed by check",
        "fael gate-broken --check <name> --files <f> [--on <sha>] [--detail \"...\"] [--json]
    (the gate failed and main fails the same way: files an issue keyed gate:<check> with the main sha and what failed; an open row on the key reports its id and writes nothing — one open row per check)",
    ),
    (
        "keys",
        "list keys with row counts",
        "fael keys [glob]
    (lists each key with its row count; a glob narrows, e.g. fael keys \"auth:*\")",
    ),
    (
        "kickoff",
        "the session brief",
        "fael kickoff [file|anchor]
    (the session brief: open rows ranked for a file, anchor or the whole repo)",
    ),
    (
        "mv",
        "record a move git can't see",
        "fael mv <old> <new>
    (record a move git can't see — anchors, uncommitted rewrites, repos without
     git; appends an alias row, the log stays append-only, nothing is rewritten)",
    ),
    (
        "intake",
        "bring tickets from the team's other systems in as ledger rows",
        "fael intake [<source>]
    (runs each source's `list` in .fael/sources.json (or the one named) with sh -c — cmd /C
     on Windows — at the repo root; every JSONL line must carry exactly ref, kind, title,
     reopen, closed, else nothing is written and the command exits 1 naming the line (so
     for a kind with no row or a key the log cannot hold); a write the ledger's own gates
     reject (a secret in a title) is printed, exits 1 and leaves the other rows saved; a
     ticket round gets one row, key ticket:<source>:<ref> (-rN when reopened), files = that
     key, by intake: bug, report, question → issue, idea → note, its text names the source's
     read and open commands; any row on the key, closed ones too, means it is left alone; a
     ticket the source closed (closed, dup:<ref>) closes its open row by intake; one open row
     per ticket: a reopen closes the earlier round, a duplicate from sync is closed on the
     next run, oldest id wins; fael runs
     only `list` and never writes to the source; prints one line per change, then a count)",
    ),
    (
        "restore",
        "revert a supersede edge",
        "fael restore [<id>]
    (revert a supersede edge with an event row — the row keeps its id and opens
     again; <id> reopens that row when one edge still hides it; an already-open row or an
     already-reverted edge is info, never an error)",
    ),
    (
        "verify",
        "re-run the command a row recorded beside a number",
        "fael verify <id>
    (a row that states a number carries three lines in its text: `cmd: <shell line that
     prints the number alone>`, `date: YYYY-MM-DD`, `result: <what it printed>`; verify
     runs cmd in the repo root and prints recorded vs now, `same` or `differs` (exit 0 or 1);
     a row another writer filed prints cmd and recorded without running (exit 0);
     it never edits the row or says which is right, so you re-file or close it. Runs only
     rows this machine's writer filed, 60s limit, no stdin; the network is not blocked)",
    ),
    (
        "purge",
        "delete a row for good",
        "fael purge <id>
    (permanently remove a leaked test row or a mistake: the row and its close
     and bump events go from every month file, tree and journal; refused when
     another row supersedes or restores it, when the id names a close event
     (use fael restore for those), when it lives in an immutable compact file,
     or when the file has lines `read` would skip — run `fael doctor --fix` first;
     the next sync keeps it from coming back; copies already in a teammate's
     journal stay until purged there too)",
    ),
    (
        "hook",
        "stdin in, stdout out; always exits 0",
        "fael hook <event> [--client c]
    (event: stop, session-start, read, edit, search or prompt; stdin in, stdout out; always exits 0)",
    ),
    (
        "stats",
        "tokens fael has put into context",
        "fael stats [--all] [section] [--json] [--rows] [--day] [--days] [--misses] [--session id] [--since d]
    (tokens fael has put into context, per machine;
     default = one short line per story (rows, value, outcome, said, friction,
     capture, warnings), each ending in its section name;
     --all = the full page the default used to print; a section prints one
     part (rows, value, outcome, across, models, capture, said, friction,
     warnings, sessions = edited sessions split by rows pushed and by chunk run);
     --session = one session's row (full id or unique prefix): client, span,
     tokens pushed by event, rows shown/in context/acted, calls, rejects, rows filed;
     --rows rides every selection as per-row detail;
     --since = only usage from that day (YYYY-MM-DD, UTC) or RFC 3339 time on,
     all = every month; default = this and last month;
     --rows = per-row pushes against open/closed/superseded, flagging noise?, plus
     what followed (shown, cut by reason, cited, pulled, acted, retrieved after cut);
     --misses = the newest text searches that matched no rows (machine-local), each with the
     per-word counts — the data a vector index would be judged by;
     --days --json = only the per-day events and tokens series, no repo logs or
     git (fast; what a board refreshes on);
     --day = today's panels per repo and summed (local day: FAEL_TZ_OFFSET
     like +07:00 wins, else the machine zone); --day --json prints DayView)",
    ),
    (
        "report",
        "one offline HTML page for a lead",
        "fael report
    (one offline HTML page answering three questions: what memory reached the
     agents, what is noise, did fael add friction — every number is a field of
     `fael stats --json` for the same window (this and last month); the file is report.html in
     the state dir, never .fael/)",
    ),
    (
        "vault",
        "the open rows as markdown files",
        "fael vault rebuild
    (hidden: project the open rows to one .md file per row under <vault>/<repo>/<kind>/ —
      the jsonl log stays the source of truth, the vault is derived and rebuild reproduces it
      byte for byte; a vault write failure warns, never fails the add or close; issue 01M8BDGV)",
    ),
    (
        "doctor",
        "check the log; --fix repairs what it can",
        "fael doctor [--fix] [--json]
     (check the log and the repo; the first line counts what needs a decision and what --fix clears now, the lines
      follow in that order and `info` (where rows live, a metric, a branch hint, machine state) comes last, never a
      problem; [Gone] and [PartGone] name the git fact behind each missing file — the commit that removed it,
      `never in git` or `deleted, not committed` — evidence, never a verdict; a kind that lists 5 examples ends
      `+N more: fael doctor --json`, which prints the rest; a flag it does not read is rejected, so --fix --dry-run
      never repairs; --fix repairs what it can: broken/torn lines move to quarantine, conflict markers are stripped,
      encoding is normalised, and the mechanically provable rows are closed — stuck [Superseded] chains, [Gone]
      rows, confirmed [Shipped] status notes; everything else stays report-only with its ready `fael close` command —
      rules and facts on a landed branch are listed as [Shipped kept], never closed; [Phantom] flags citations of ids
      with no row behind them — in rows, in close reasons and in the prose of every *.md in the repo (fenced code
      skipped); [NoVerdict] lists rows on a file over the 1 MiB push cap — push never says whether it changed since the
      row was written (note only, never --fix); [Unstamped] lists rows with no file stamp — `fael bump <id>` stamps
      one you checked is still true (note only, never --fix); [Owner dormant] lists the user's decisions whose files
      all changed unjudged — ask the user for each verdict (note only, never --fix); [Secret] flags a row that holds a token — rotate it,
      then `fael purge <id>` (never --fix); --json prints each problem's full row ids for a cleanup pass)",
    ),
    (
        "compact",
        "fold old rows per writer",
        "fael compact
    (fold old rows into per-writer summaries)",
    ),
    (
        "import",
        "import another clone's log",
        "fael import <path>
    (import rows from a log file, a log dir or a repo root (its journal plus any .fael/log); a close folds into its
     row; importing twice is safe)",
    ),
    (
        "sync",
        "push and ingest writer journals",
        "fael sync
    (push this writer's journal to refs/fael/<repo-id>/<writer> on the remote
     and ingest every writer's ref back; the remote is git config fael.remote,
     set on purpose, never defaulted: git config fael.remote <url>)",
    ),
    (
        "mcp",
        "MCP server on stdio",
        "fael mcp
    (serve find/add/close/chunk over stdio for MCP clients)",
    ),
    (
        "install",
        "install hooks and skills for a client",
        "fael install [--preset multi-agent]
    (install hooks and skills for an agent client;
     --preset multi-agent writes the repo's .fael/config.toml from proven defaults only
     (no new behavior: the file parses to Config::default), leaving an existing
     config alone — one setup for multi-agent teams, then no hand-tuning)",
    ),
    (
        "upgrade",
        "update the binary, hooks and skills (alias: update)",
        "fael upgrade
    (updates the binary by the channel it came from — brew, npm or the shell/ps1 installer's fael-update — then the new binary writes hooks and skills; asks first; `fael update` is the same; session-start runs `--auto` itself once a day, detached — off with FAEL_NO_AUTO_UPDATE=1 or `auto_update = false` in ~/.config/fael/config.toml)",
    ),
];
