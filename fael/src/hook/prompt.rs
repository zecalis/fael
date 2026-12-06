//! The prompt hook. The key pointer it used to say earned 497 of 2214 (22%,
//! decision 01M5528X) and was cut, and the per-turn mark it kept for the
//! gone-check ask went with that ask. It says one thing now: a prompt that is
//! a fael crew `chunk <verb> …` command, when `fael-crew` is installed, is
//! handed back as the `fael chunk …` call to run — an opencode agent given
//! `chunk start <uid>` ran `fael claim <uid>` twice before it found the verb
//! (2026-12-06). Every other prompt reads nothing and says nothing.

use super::asks::{UsageMeta, hook_meta};
use super::protocol::{Event, Reply, ctx};
use super::say::{Kind, Line, Outbox};
use super::say_card::At;
use super::usage::record_usage;

/// The longest prompt read as a command: past it, it is prose that mentions one.
const MAX_COMMAND: usize = 300;

pub(crate) fn prompt(e: &Event) -> Reply {
    let Some((cmd, verb)) = e.text.as_deref().and_then(crew_command) else {
        return Reply::default();
    };
    if crate::crew::locate().is_none() {
        return Reply::default();
    }
    let Some(c) = ctx(e) else {
        return Reply::default();
    };
    let mut out = Outbox::open(At::Prompt, None);
    out.say(Line {
        kind: Kind::CrewCommand { verb: verb.into() },
        text: format!("fael: `{cmd}` is a fael crew command — run it: `fael {cmd}`\n"),
    });
    let r = out.reply();
    let meta = UsageMeta {
        said: r.said(),
        ..hook_meta(&c, None, false)
    };
    record_usage(
        &c.client,
        "prompt",
        &c.repo.root,
        r.context().unwrap_or_default(),
        &[],
        &meta,
    );
    r
}

/// One line `chunk <verb> …` with a verb `fael chunk` takes, after an optional
/// `fael ` or `/`: the command as typed (no `fael `) and its verb.
pub(super) fn crew_command(text: &str) -> Option<(String, &'static str)> {
    let t = text.trim();
    let t = t.strip_prefix('/').unwrap_or(t);
    let t = t.strip_prefix("fael ").unwrap_or(t).trim_start();
    if t.contains('\n') || t.len() > MAX_COMMAND {
        return None;
    }
    let mut words = t.split_whitespace();
    if words.next() != Some("chunk") {
        return None;
    }
    let w = words.next()?;
    let verb = crate::crew::CHUNK_VERBS.iter().find(|v| **v == w)?;
    Some((t.to_string(), verb))
}

#[cfg(test)]
mod tests {
    use super::crew_command;

    #[test]
    fn a_chunk_command_is_read_and_prose_is_not() {
        let uid = "01M94DR6WFV4X8ZA3H0GJEQ7J2";
        for p in [
            format!("chunk start {uid}"),
            format!("  fael chunk start {uid}\n"),
            format!("/chunk start {uid}"),
        ] {
            let (cmd, verb) = crew_command(&p).unwrap_or_else(|| panic!("{p:?}"));
            assert_eq!(
                (cmd.as_str(), verb),
                (format!("chunk start {uid}").as_str(), "start")
            );
        }
        assert_eq!(crew_command("chunk show 01C").map(|c| c.1), Some("show"));
        for p in [
            "",
            "plan the next feature",
            "run the tests",
            "chunk this file into parts",
            "chunk start 01C\nthen review the diff",
            "please chunk start 01C",
        ] {
            assert_eq!(crew_command(p), None, "{p:?}");
        }
        assert_eq!(
            crew_command(&format!("chunk note 01C {}", "x".repeat(400))),
            None
        );
    }
}
