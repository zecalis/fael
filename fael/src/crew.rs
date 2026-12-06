//! `fael plan|chunk|board|sweep|run` are fael crew's: `fael-crew` runs them, `fael`
//! only hands the argv over. The child inherits stdin and stdout; its stderr is copied through
//! as it arrives and kept, so a reject it printed is still counted in the usage log here.

use crate::hook;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

/// The verbs that live in `fael-crew` (crate-cut: their help lives there too,
/// and `hook::friction::command` names them so usage rows keep their command).
pub(crate) const VERBS: [&str; 5] = ["plan", "chunk", "board", "sweep", "run"];

/// The verbs `chunk` takes — what usage lines and the call line's `sub` name
/// (crew owns the verbs; this copy only tallies them, contract 5.0).
pub(crate) const CHUNK_VERBS: &[&str] = &[
    "add", "show", "status", "start", "edit", "move", "note", "touch", "wait", "after", "unafter",
    "ask", "reply", "answer", "done", "accept", "drop", "park", "unpark", "apply", "approve",
];

/// The verbs `plan` takes — `show` is `export` by another name.
pub(crate) const PLAN_VERBS: &[&str] = &[
    "new", "export", "show", "apply", "edit", "park", "unpark", "done", "undone", "drop", "list",
    "lint",
];

/// Not found: say how to get it (one line, exit 1).
const MISSING: &str = "fael: plan/chunk/board are fael crew, which ships apart from fael — install it from your fael crew delivery";

/// The oldest `fael-crew` this fael works with (plan crew-v2 §5h: a floor, not lockstep — fael
/// and crew version on their own). A newer crew is silent; fael only says so when crew is older.
const CREW_FLOOR: &str = "0.123.3";

/// The binary: next to this one (a `cargo install`, a test build), else on PATH.
fn locate() -> Option<PathBuf> {
    let name = format!("fael-crew{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(&name)))
        .filter(|p| p.is_file());
    beside.or_else(|| {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|d| d.join(&name))
            .find(|p| p.is_file())
    })
}

/// `Some(exit code)` when `argv` names a crew verb — run, counted, and its exit code returned —
/// else `None` and `fael` carries on. The verb is read off the raw argv, not
/// the parser: a `--help`/`-h` flag never parses, but `fael chunk --help` is
/// still crew's to answer (comment at the call site). `--` ends the scan.
pub(crate) fn dispatch(argv: &[String]) -> Option<ExitCode> {
    let mut words = argv
        .iter()
        .take_while(|x| *x != "--")
        .filter(|x| !x.starts_with('-'));
    let first = words.next().map(String::as_str);
    let second = words.next().map(String::as_str);
    let crew = match first {
        Some(c) if VERBS.contains(&c) => true,
        // `fael help <verb>`: the help request names the verb second
        Some("help") if second.is_some_and(|w| VERBS.contains(&w)) => true,
        _ => false,
    };
    if !crew {
        return None;
    }
    let Some(bin) = locate() else {
        // crate-cut: crew help lives in fael-crew now — without the binary
        // even a help request only says how to install it.
        eprintln!("{MISSING}");
        return Some(ExitCode::FAILURE);
    };
    if let Some(w) = stale_warning(&bin) {
        eprintln!("{w}");
    }
    let (code, err) = match exec(&bin, argv) {
        Ok(done) => done,
        Err(e) => {
            eprintln!("fael: cannot run {}: {e}", bin.display());
            return Some(ExitCode::FAILURE);
        }
    };
    let res = match code {
        0 => Ok(ExitCode::SUCCESS),
        _ => Err(reject_block(&err)),
    };
    hook::record_cli(argv, &res);
    Some(ExitCode::from(code))
}

/// `fael --help --all` with no command named: one line naming the fael crew verbs, only when
/// `fael-crew` is installed — without it they cannot run, so help stays core-only, and default
/// help never shows them (plan `cli-tiers`). An agent reading help alone took `claim <chunk uid>`
/// for a chunk start (opencode, 2026-12-06).
pub(crate) fn help_line(argv: &[String]) -> Option<String> {
    let words: Vec<&String> = argv.iter().take_while(|x| *x != "--").collect();
    let all = words.iter().any(|x| *x == "--all");
    let named = words
        .iter()
        .any(|a| !a.starts_with('-') && a.as_str() != "help");
    if !all || named {
        return None;
    }
    locate()?;
    Some(format!(
        "\nfael crew (fael-crew installed): {} — `fael chunk start <uid>` starts a chunk; 'fael <verb> --help' for each.",
        VERBS.join(" · ")
    ))
}

/// One line when the installed `fael-crew` is older than `CREW_FLOOR`.
fn stale_warning(bin: &PathBuf) -> Option<String> {
    let out = Command::new(bin).arg("--version").output().ok()?;
    below_floor(CREW_FLOOR, &String::from_utf8_lossy(&out.stdout))
}

/// `said` is the child's `--version` line (`fael-crew X.Y.Z`); a version it cannot read is silent.
fn below_floor(floor: &str, said: &str) -> Option<String> {
    let theirs = said.split_whitespace().last()?;
    let (t, f) = (triple(theirs)?, triple(floor)?);
    (t < f).then(|| {
        format!("fael: fael-crew is {theirs}, this fael needs {floor} or newer — update it from your fael crew delivery")
    })
}

fn triple(v: &str) -> Option<(u64, u64, u64)> {
    let mut n = v.split('.').map(|p| p.parse::<u64>().ok());
    Some((n.next()??, n.next()??, n.next()??))
}

/// Run it: the exit code (a signal is 1) and everything it wrote to stderr.
fn exec(bin: &PathBuf, argv: &[String]) -> std::io::Result<(u8, String)> {
    let mut cmd = Command::new(bin);
    cmd.args(argv).stderr(Stdio::piped());
    // fael-crew calls back into this binary for the ledger's own writes
    if let Ok(me) = std::env::current_exe() {
        cmd.env("FAEL_BIN", me);
    }
    let mut child = cmd.spawn()?;
    let mut pipe = child.stderr.take().expect("stderr is piped");
    let tee = std::thread::spawn(move || {
        let (mut kept, mut buf) = (Vec::new(), [0u8; 4096]);
        let mut out = std::io::stderr();
        while let Ok(n) = pipe.read(&mut buf) {
            if n == 0 {
                break;
            }
            let _ = out.write_all(&buf[..n]).and_then(|()| out.flush());
            kept.extend_from_slice(&buf[..n]);
        }
        String::from_utf8_lossy(&kept).into_owned()
    });
    let status = child.wait()?;
    let err = tee.join().unwrap_or_default();
    let code = status.code().map_or(1, |c| u8::try_from(c).unwrap_or(1));
    Ok((code, err))
}

/// The error the child ended on: its last `rejected:` line to the end, else all it said.
fn reject_block(err: &str) -> String {
    let err = err.trim_end();
    let at = err
        .match_indices("rejected:")
        .map(|(i, _)| i)
        .filter(|&i| i == 0 || err.as_bytes()[i - 1] == b'\n')
        .last();
    at.map_or(err, |i| &err[i..]).to_string()
}

/// The MCP server's own env names its launcher (an editor), not the calling agent; fael-crew's
/// resolver would bind `run.session` to it. A caller's session rides as the `--session` arg.
fn clear_client_identity(cmd: &mut Command) {
    for k in ["FAEL_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID"] {
        cmd.env_remove(k);
    }
}

/// Run a crew verb in `dir` with its output captured: stdout trimmed, or its stderr as the
/// error — what the MCP `chunk` tool returns, so an agent sees what the CLI would print.
pub(crate) fn capture(args: &[String], dir: &std::path::Path) -> Result<String, String> {
    let bin = locate().ok_or(MISSING)?;
    let mut cmd = Command::new(&bin);
    cmd.args(args).current_dir(dir);
    clear_client_identity(&mut cmd);
    // a replaced MCP server hands the write to the installed fael, not its own old exe
    if let Some(me) = crate::mcp::installed_exe().or_else(|| std::env::current_exe().ok()) {
        cmd.env("FAEL_BIN", me);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("fael: cannot run {}: {e}", bin.display()))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::{below_floor, clear_client_identity};
    use std::process::Command;

    /// 01M67F3X: an MCP start with CODEX_THREAD_ID=inherited-editor must not persist it.
    #[test]
    fn mcp_subprocess_drops_inherited_client_identity() {
        let mut cmd = Command::new("true");
        cmd.env("CODEX_THREAD_ID", "inherited-editor");
        clear_client_identity(&mut cmd);
        for k in ["FAEL_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID"] {
            let set = cmd.get_envs().find(|(n, _)| *n == k).unwrap();
            assert!(set.1.is_none(), "{k} still passed to fael-crew");
        }
    }

    #[test]
    fn floor_is_silent_at_or_above_and_names_both_below() {
        assert_eq!(below_floor("0.123.3", "fael-crew 0.123.3\n"), None);
        assert_eq!(below_floor("0.123.3", "fael-crew 0.124.0\n"), None);
        assert_eq!(below_floor("0.123.3", "fael-crew 1.0.0\n"), None);
        let w = below_floor("0.123.3", "fael-crew 0.99.9\n").unwrap();
        assert!(w.contains("0.99.9") && w.contains("0.123.3"));
        assert_eq!(below_floor("0.123.3", ""), None);
        assert_eq!(below_floor("0.123.3", "fael-crew dev\n"), None);
    }
}
