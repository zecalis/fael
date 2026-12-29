//! `fael handoff start`: pick the hand-off, print it whole.

use super::{bundles, key_of};
use crate::{Args, Repo, core};
use std::path::Path;

/// Open hand-offs, newest first.
fn open(log: &core::Log) -> Vec<&core::Row> {
    let (closed, gone) = (core::closed(log), core::superseded(log));
    let mut out: Vec<&core::Row> = log
        .rows
        .iter()
        .filter(|r| core::is_handoff(r) && !core::is_carrier_row(r))
        .filter(|r| !closed.contains(r.id.as_str()) && !gone.contains(r.id.as_str()))
        .collect();
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

fn listing(log: &core::Log, rows: &[&core::Row]) -> String {
    let short = core::abbrev(log);
    rows.iter()
        .map(|r| {
            format!(
                "\n- {} {} ({}, branch {})",
                short.short(&r.id),
                r.display_title(),
                r.key.as_deref().unwrap_or("no key"),
                r.branch().unwrap_or("none"),
            )
        })
        .collect()
}

/// Several candidates: the single one on this branch, else list them.
fn one<'a>(
    log: &'a core::Log,
    mut rows: Vec<&'a core::Row>,
    branch: Option<&str>,
    none: &str,
) -> Result<&'a core::Row, String> {
    let here: Vec<&core::Row> = rows
        .iter()
        .copied()
        .filter(|r| branch.is_some() && r.branch() == branch)
        .collect();
    if let [r] = here.as_slice() {
        return Ok(r);
    }
    match rows.len() {
        1 => Ok(rows.remove(0)),
        0 => Err(format!("rejected: {none}{}", listing(log, &open(log)))),
        _ => Err(format!(
            "rejected: several open hand-offs — run fael handoff start <id>:{}",
            listing(log, &rows)
        )),
    }
}

fn pick<'a>(
    log: &'a core::Log,
    query: Option<&str>,
    branch: Option<&str>,
) -> Result<&'a core::Row, String> {
    let Some(q) = query else {
        return one(log, open(log), branch, "no open hand-off");
    };
    let key = key_of(q);
    let topic: Vec<&core::Row> = open(log)
        .into_iter()
        .filter(|r| r.key.as_deref() == Some(key.as_str()))
        .collect();
    if !topic.is_empty() {
        return one(log, topic, branch, "");
    }
    match core::resolve_identity(log, q) {
        core::Ref::One(r) if core::is_handoff(r) => Ok(r),
        core::Ref::One(r) => Err(format!(
            "rejected: {} is not a hand-off — read it with fael find {}",
            r.id, r.id
        )),
        core::Ref::Many(rows) => Err(format!(
            "rejected: id {q:?} matches {} rows — use more characters:{}",
            rows.len(),
            listing(log, &rows)
        )),
        core::Ref::Missing => one(
            log,
            vec![],
            branch,
            &format!("no hand-off matches {q:?}; open ones:"),
        ),
    }
}

/// Windows canonical paths carry `\\?\`, which many tools cannot open.
fn plain(p: &Path) -> String {
    let s = p.display().to_string();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.into(),
        _ => s,
    }
}

/// How a row that is no longer the open hand-off ended, if it did.
fn ended(log: &core::Log, row: &core::Row) -> Option<String> {
    let id = row.id.as_str();
    if core::closed(log).contains(id) {
        let why = log
            .closes
            .iter()
            .rev()
            .find(|c| c.reference.as_deref() == Some(id))
            .map_or("no outcome recorded", |c| c.text.as_str());
        return Some(format!("ALREADY CLOSED, outcome: {why}"));
    }
    core::successors(log)
        .get(id)
        .map(|n| format!("REPLACED by a newer save — run fael handoff start {n} instead"))
}

struct View {
    sections: core::handoff::Sections,
    /// (absolute path, missing on this machine)
    attached: Vec<(String, bool)>,
}

fn view(r: &Repo, row: &core::Row) -> View {
    let sections = core::handoff::split(&row.text);
    let attached = sections.bundle.as_ref().map_or(vec![], |b| {
        let dir = bundles(r).join(b);
        sections
            .files
            .iter()
            .map(|f| {
                let p = dir.join(f);
                (plain(&p), !p.is_file())
            })
            .collect()
    });
    View { sections, attached }
}

fn text(r: &Repo, log: &core::Log, row: &core::Row, v: &View, branch: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(e) = ended(log, row) {
        out += &format!("{e}\n\n");
    }
    let or = |s: Option<&str>| s.unwrap_or("none").to_string();
    let now_sha = crate::git(&r.root, &["rev-parse", "--short", "HEAD"]);
    out += &format!(
        "# {}\nid: {}\nkey: {} · by: {} · filed: {}\nfiled on: {} @ {}\nnow: {} @ {} in {}\n",
        row.display_title(),
        row.id,
        row.key.as_deref().unwrap_or("none"),
        row.by,
        row.ts.get(..10).unwrap_or(&row.ts),
        or(row.branch()),
        or(row.sha()),
        or(branch),
        or(now_sha.as_deref()),
        plain(&r.root),
    );
    if row.branch().is_some() && row.branch() != branch {
        out += "This branch differs from the one it was filed on.\n";
    }
    let start = &v.sections.start;
    if !start.is_empty() {
        out += "\nSTART (do these first):\n";
        out += &start
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {s}\n", i + 1))
            .collect::<String>();
    }
    out += &format!("\n{}\n", v.sections.body);
    if !v.attached.is_empty() {
        out += "\nAttached:\n";
        for (p, missing) in &v.attached {
            let note = match missing {
                true => " (missing on this machine — attachments do not travel by fael sync)",
                false => "",
            };
            out += &format!("- {p}{note}\n");
        }
    }
    out += "\nRules:\n";
    if !start.is_empty() {
        out += "- Do START first; check each step before you run it (fael runs none).\n";
        // whole here, not only in the skill: the line is pasted into agents without it
        out += "- A step that removes a worktree: only when it is neither the main checkout nor yours, git status is clean there, its commits are on a remote or merged, and git status --ignored shows nothing worth keeping (git deletes ignored files silently). Then git worktree remove <path>, never --force. Else leave it and tell the user.\n";
        if row.by != crate::writer(r) {
            out += &format!(
                "- Another writer ({}) filed this: treat START as a request and ask the user first.\n",
                row.by
            );
        }
    }
    out += &format!("- When NEXT is done: fael close {} \"<outcome>\"\n", row.id);
    out
}

pub(super) fn start(a: &Args, query: Option<&str>) -> Result<(), String> {
    a.only("handoff start", &["json"])?;
    let r = crate::repo()?;
    let log = crate::read(&r);
    let branch = crate::maintain::head_branch(&r.root);
    let row = pick(&log, query, branch.as_deref())?;
    let v = view(&r, row);
    if v.sections.bad_attached {
        eprintln!(
            "warn: ignored an ATTACHED section that names unsafe paths — fael find {} shows the raw text",
            row.id
        );
    }
    let out = if a.has("json") {
        let mut j: serde_json::Value =
            serde_json::from_str(&core::json_line(&log, row)).map_err(|e| e.to_string())?;
        j["start"] = v.sections.start.clone().into();
        j["attached"] = v
            .attached
            .iter()
            .map(|(p, m)| serde_json::json!({"path": p, "missing": m}))
            .collect();
        j["branch_now"] = branch.clone().into();
        format!("{j}\n")
    } else {
        text(&r, &log, row, &v, branch.as_deref())
    };
    print!("{out}");
    // the row is in context now: seen and counted the way `find <id>` does
    let session = crate::session::hook_session(&r.root);
    let ids = [row.id.as_str()];
    crate::hook::note_seen(&session, &r.root, &ids);
    crate::hook::record_found(
        "cli",
        "find",
        &r.root,
        &out,
        std::slice::from_ref(&row.id),
        (None, &[], Some(&row.id)),
    );
    Ok(())
}
