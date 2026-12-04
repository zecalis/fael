//! Ask accounting (PLAN-fael-durable-log chunk 3a): every warning line fael
//! puts in front of the agent lands in usage.jsonl with its stable `code`
//! (`codes::warning`), never its text. Rejects are not asks here: the `call`
//! line (`friction`) counts each one once, with its reason. The read half (transcript
//! tokens, metrics) lives in `askstats`; estimates stay labelled `est`, never
//! `token`.

use super::askstats::{RealTokens, transcript_sum, transcript_usage};
use super::protocol::Ctx;
use super::state::now_rfc3339;
use crate::core;
use std::path::Path;

pub(crate) use crate::core::stats::ASK_WARN;

/// Optional half of a usage row: what kind of ask this was (absent on plain
/// pushes), the session it belongs to (absent outside hooks), the sub-agent
/// whose context it landed in (absent on the session's own thread), and the
/// real tokens of the round that just ended (absent without a transcript
/// `usage`), and what the reply said per kind (`Reply::said`, absent when empty).
#[derive(Default)]
pub(crate) struct UsageMeta<'a> {
    pub ask: Option<&'a str>,
    pub session: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub real: Option<RealTokens>,
    pub said: &'a [super::say::Said],
    /// The repo-relative files a push was about (absent on every other line):
    /// what lets stats see two sessions at one file, and the push's decision record.
    pub files: &'a [String],
    /// A push's decision record (`decision::record`): its keys join the line.
    pub decision: Option<&'a serde_json::Value>,
}

/// Append one usage row, fail-open like the rest of this module: accounting
/// must never fail the command it rode along with. A run inside a scratch
/// repo (a smoke test or benchmark without `FAEL_STATE_DIR`) never lands in
/// the machine's usage: it is not real work, and its `repo` only bloats
/// stats and the find owner index (issue 01M56WGH).
pub(crate) fn append_row(mut row: serde_json::Value) {
    slim(&mut row);
    if row
        .get("repo")
        .and_then(|r| r.as_str())
        .is_some_and(|r| !r.is_empty() && crate::core::repos::is_scratch(Path::new(r)))
    {
        return;
    }
    // one write per row: concurrent writers can no longer splice bytes
    // mid-line the way writeln!'s chunked Display writes did.
    let mut line = row.to_string();
    line.push('\n');
    super::usage_files::append(line.as_bytes());
}

/// Smaller rows at write (decision 01M5WC02 B1): `session` as the transcript's
/// stem, and the zero/empty defaults left out — every reader defaults on
/// absence. `flags` stays: a call line carrying the list marks the window
/// `by_flag` counts over.
fn slim(row: &mut serde_json::Value) {
    let Some(o) = row.as_object_mut() else { return };
    if let Some(s) = o.get("session").and_then(|s| s.as_str()) {
        let stem = crate::core::stats::session_stem(s).to_string();
        o.insert("session".into(), stem.into());
    }
    for k in ["bytes", "est_tokens", "npos"] {
        if o.get(k).is_some_and(|v| v.as_u64() == Some(0)) {
            o.remove(k);
        }
    }
    if o.get("ids")
        .is_some_and(|v| v.as_array().is_some_and(|a| a.is_empty()))
    {
        o.remove("ids");
    }
}

/// The usage meta for a hook event: the ask type, the session, and the
/// transcript's latest `usage` — unless `real` is false (session-start: no
/// round completed yet, so the transcript's past tells nothing).
pub(crate) fn hook_meta<'a>(c: &'a Ctx, ask: Option<&'a str>, real: bool) -> UsageMeta<'a> {
    UsageMeta {
        ask,
        session: session_meta(&c.session),
        agent: (!c.agent.is_empty()).then_some(c.agent.as_str()),
        real: real.then(|| transcript_usage(&c.session)).flatten(),
        said: &[],
        files: &[],
        decision: None,
    }
}

/// At a session's stop: its whole transcript summed once, on one
/// `session-tokens` line (the last per session wins in stats; the session
/// total rides `real_tokens`). Nothing is written for a client whose
/// transcript carries no Claude `usage` (Codex, OpenCode): stats reads that as
/// unknown, never 0. Fail-open like every usage write.
pub(crate) fn record_session_tokens(e: &super::protocol::Event) {
    let (Some(session), Some(cwd)) = (
        e.session.as_deref().filter(|s| !s.is_empty()),
        e.cwd.as_deref(),
    ) else {
        return;
    };
    let (Some(t), Ok(repo)) = (transcript_sum(session), crate::repo_at(Path::new(cwd))) else {
        return;
    };
    let meta = UsageMeta {
        session: Some(session),
        real: Some(t),
        ..UsageMeta::default()
    };
    let client = e.client.as_deref().unwrap_or("neutral");
    append_row(super::usage::usage_row(
        client,
        "session-tokens",
        &repo.root,
        "",
        &[],
        &meta,
    ));
}

/// This hook event's session for usage rows — absent outside hooks, so
/// session-less rows never join a per-session metric.
fn session_meta(session: &str) -> Option<&str> {
    (!session.is_empty()).then_some(session)
}

/// Every warning line the agent reads is an ask — the caller already printed
/// them; this counts them next to the rejects. Info lines without the
/// `warning:` prefix (self-heal's `superseded <id>`) ride the same vec to the
/// agent but cost no round, so they never count here — symmetric with the
/// `rejected:` gate on rejects.
pub(crate) fn record_asks(
    client: &str,
    ask: &str,
    event: &str,
    repo: Option<&Path>,
    texts: &[String],
) {
    for t in texts {
        if ask == ASK_WARN && !t.starts_with("warning:") {
            continue;
        }
        record_ask(client, ask, event, repo, t);
    }
}

/// One warning line the agent has to answer. `repo` is `None` when the call
/// never resolved one — those rows still count, they just skip the temp-dir
/// filter and the per-repo joins.
fn record_ask(client: &str, ask: &str, event: &str, repo: Option<&Path>, text: &str) {
    append_row(ask_row(client, ask, event, repo, text));
}

/// Warnings on a row just filed (`add`, `mcp-add`): like `record_asks`, plus
/// the row id under `row` (not `ids` — those count as pushes) and its writer
/// session, so add-side asks join the row and the session that wrote it.
pub(crate) fn record_row_asks(
    client: &str,
    event: &str,
    root: &Path,
    row: &core::Row,
    texts: &[String],
) {
    for t in texts.iter().filter(|t| t.starts_with("warning:")) {
        let mut v = ask_row(client, ASK_WARN, event, Some(root), t);
        v["row"] = row.id.as_str().into();
        if let Some(s) = row.session() {
            v["session"] = s.into();
        }
        append_row(v);
    }
}

fn ask_row(
    client: &str,
    ask: &str,
    event: &str,
    repo: Option<&Path>,
    text: &str,
) -> serde_json::Value {
    let mut v = serde_json::json!({
        "ts": now_rfc3339().unwrap_or_default(),
        "repo": repo.map(|r| r.to_string_lossy().into_owned()).unwrap_or_default(),
        "client": client,
        "event": event,
        "ask": ask,
        "bytes": text.len(),
        "est_tokens": core::est_tokens(text),
    });
    if ask == ASK_WARN {
        v["code"] = super::codes::warning(text).into();
    }
    // a CLI close's warnings belong to the calling session: the env names it
    // even before the session's first recorded edit, so the line joins the
    // per-session metrics (`slim` stems it at write). `mcp-close` rides a
    // different event and the MCP server's env reads empty — those lines stay
    // session-less by design.
    if event == "close" {
        let s = crate::session::env_session_for(repo);
        if !s.is_empty() {
            v["session"] = s.into();
        }
    }
    v
}

/// Bytes the agent pays every session before saying anything: the bundled
/// SKILL.md plus the MCP tool schemas — both local, no fetch. The chunk-6
/// ceiling test pins these; stats shows them so the cut is verifiable.
///
/// SKILL.md is normalised to LF before measuring so the count is identical
/// on every checkout — Windows git autocrlf would otherwise inflate it
/// (CRLF) vs LF checkouts and break the stats golden tests there.
pub(crate) fn constants() -> (usize, usize, usize, usize) {
    const SKILL: &str = include_str!("../../skill/SKILL.md");
    let skill = SKILL.replace("\r\n", "\n");
    let schema = crate::schema::schema_json();
    (
        skill.len(),
        core::est_tokens(&skill),
        schema.len(),
        core::est_tokens(&schema),
    )
}
