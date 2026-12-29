//! `fael handoff save|start` (decision product:handoff-start): one paste line
//! that resumes work in any agent with a shell. `save` files the `<topic>:handoff`
//! todo through the `add` path, with files copied beside the journal and steps
//! for the next session; `start` prints it all. fael prints a step and never
//! runs one — a row can arrive by sync from another writer.

mod start;

use crate::{Args, Repo, core, write};
use std::path::{Path, PathBuf};

const MAX_ATTACH_BYTES: u64 = 50 * 1024 * 1024;

pub(crate) fn cmd(a: &Args, rest: &[String]) -> Result<(), String> {
    match rest {
        [v, topic, text] if v == "save" => save(a, topic, text),
        [v] if v == "start" => start::start(a, None),
        [v, q] if v == "start" => start::start(a, Some(q)),
        _ => Err(
            "rejected: wrong arguments for \"handoff\" — try 'fael handoff save <topic> \"<text>\" --title \"<t>\"' or 'fael handoff start [topic|id]'"
                .into(),
        ),
    }
}

/// `<topic>:handoff`, never doubled.
fn key_of(topic: &str) -> String {
    match topic.ends_with(":handoff") {
        true => topic.into(),
        false => format!("{topic}:handoff"),
    }
}

/// Where bundles live: beside the journal, shared by every worktree.
fn bundles(r: &Repo) -> PathBuf {
    r.work_dir().join("handoff")
}

/// The files to attach, each with its bare name — all checked before a byte
/// is copied.
fn attachments(paths: &[String]) -> Result<Vec<(PathBuf, String)>, String> {
    let (mut out, mut total) = (Vec::<(PathBuf, String)>::new(), 0u64);
    for p in paths {
        let path = PathBuf::from(p);
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| format!("rejected: --attach {p:?}: {e}"))?;
        if !meta.is_file() {
            return Err(format!(
                "rejected: --attach {p:?} is not a regular file (a directory or a link)"
            ));
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| core::handoff::plain_name(n))
            .ok_or(format!(
                "rejected: --attach {p:?}: rename it — a name with a line break, ':', '\\', or an edge space or dot cannot be attached"
            ))?
            .to_string();
        // macOS and Windows fold case: A.png would overwrite a.png
        let low = name.to_lowercase();
        if out.iter().any(|(_, n)| n.to_lowercase() == low) {
            return Err(format!("rejected: two attachments are named {name:?}"));
        }
        total += meta.len();
        out.push((path, name));
    }
    if total > MAX_ATTACH_BYTES {
        return Err(format!(
            "rejected: attachments total {total} bytes, over 50 MB"
        ));
    }
    Ok(out)
}

fn copy_into(dir: &Path, files: &[(PathBuf, String)]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (from, name) in files {
        let err = |e| format!("rejected: --attach {}: {e}", from.display());
        let mut src = std::fs::File::open(from).map_err(err)?;
        let mut dst = std::fs::File::create_new(dir.join(name)).map_err(err)?;
        std::io::copy(&mut src, &mut dst).map_err(err)?;
    }
    Ok(())
}

fn steps(a: &Args) -> Result<Vec<String>, String> {
    a.many("start")
        .iter()
        .map(|s| {
            let s = s.trim();
            match !s.is_empty() && core::handoff::one_line(s) {
                true => Ok(s.to_string()),
                false => Err(format!(
                    "rejected: --start {s:?} — a step is one non-empty line"
                )),
            }
        })
        .collect()
}

fn save(a: &Args, topic: &str, text: &str) -> Result<(), String> {
    a.only(
        "handoff save",
        &["files", "title", "attach", "start", "json"],
    )?;
    let topic = topic.trim();
    if topic.is_empty() || topic == ":handoff" || text.trim().is_empty() {
        return Err("rejected: handoff save needs a topic and a text".into());
    }
    // a section already at the end would read back as one fael wrote
    let had = core::handoff::split(text);
    if !had.start.is_empty() || had.bundle.is_some() || had.bad_attached {
        return Err(
            "rejected: the text ends with a START:/ATTACHED section — pass steps with --start and files with --attach"
                .into(),
        );
    }
    let start = steps(a)?;
    let files = attachments(&a.many("attach"))?;
    let r = crate::repo()?;
    let bundle = (!files.is_empty()).then(core::ulid);
    let dir = bundle.as_ref().map(|b| bundles(&r).join(b));
    let drop_bundle = || {
        if let Some(d) = &dir {
            let _ = std::fs::remove_dir_all(d);
        }
    };
    if let Some(d) = &dir {
        copy_into(d, &files).inspect_err(|_| drop_bundle())?;
    }
    let names: Vec<String> = files.into_iter().map(|(_, n)| n).collect();
    let body = core::handoff::compose(
        text,
        &start,
        bundle.as_deref().map(|b| (b, names.as_slice())),
    );
    let opts = write::AddOpts {
        key: Some(key_of(topic)),
        to: None,
        from: None,
        title: a.one("title"),
        revisit: None,
        urgent: core::Urgent::Unset,
        supersedes: None,
        follows: None,
        force: false,
        by: None,
    };
    let (row, path, warns) =
        write::add_row(&r, "todo", &body, &a.files(), opts).inspect_err(|_| drop_bundle())?;
    // an identical open row answered instead: nothing names this bundle
    if bundle.as_deref().is_some_and(|b| !row.text.contains(b)) {
        drop_bundle();
    }
    crate::filed(a, &r, &row, &path, &warns);
    crate::print_held(a, &r, &row);
    let log = crate::read(&r);
    let short = core::abbrev(&log).with(&row.id).short(&row.id).to_string();
    let paste = format!(
        "Run \"fael handoff start {short}\" in this repo and continue from what it prints."
    );
    match a.has("json") {
        true => eprintln!("{paste}"),
        false => println!("{paste}"),
    }
    Ok(())
}

/// `fael purge` of a row: delete its bundle unless another row names it too.
/// `log` is the one read before the purge. Returns the bundle deleted.
pub(crate) fn purge_bundle(r: &Repo, log: &core::Log, id: &str) -> Result<Option<String>, String> {
    let bundle = log
        .rows
        .iter()
        .find(|x| x.id == id && !x.text.is_empty())
        .and_then(|x| core::handoff::split(&x.text).bundle);
    let Some(bundle) = bundle else {
        return Ok(None);
    };
    let low = bundle.to_lowercase();
    let shared = crate::read(r)
        .rows
        .iter()
        .any(|x| x.id != id && x.text.to_lowercase().contains(&low));
    let dir = bundles(r).join(&bundle);
    if shared || !dir.is_dir() {
        return Ok(None);
    }
    std::fs::remove_dir_all(&dir).map_err(|e| {
        format!(
            "purged the row, but not its attachments {}: {e}",
            dir.display()
        )
    })?;
    Ok(Some(bundle))
}
