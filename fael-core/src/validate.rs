use crate::{
    CORE_KINDS, Config, HANDOFF_BYTES_MAX, KEY_MAX, ROW_BYTES_MAX, Row, anchor, is_handoff,
};
use std::path::Path;

/// Check an add row before it is written. `Err` is the message shown to the agent:
/// it says what is wrong and how to fix the call.
pub fn validate(row: &Row, cfg: &Config) -> Result<(), String> {
    if !CORE_KINDS.contains(&row.kind.as_str()) && !cfg.kinds.contains(&row.kind) {
        let mut all: Vec<&str> = CORE_KINDS.to_vec();
        all.extend(cfg.kinds.iter().map(String::as_str));
        return Err(format!(
            "rejected: kind must be one of {} (+ config.kinds) — got {:?}",
            all.join("|"),
            row.kind
        ));
    }
    if row.files.is_empty() || row.files.iter().any(|f| f.trim().is_empty()) {
        return Err("rejected: files is required — name the file(s) this is about".into());
    }
    if let Some(f) = row.files.iter().find(|f| !canonical(f)) {
        return Err(format!(
            "rejected: files entry {f:?} is not repo-relative — write it like src/auth.rs (no ./, .., absolute path or \\); run it through normalize_files first"
        ));
    }
    if let Some(k) = &row.key {
        valid_key(k)?;
    }
    if let Some(t) = row.to_who()
        && t.trim().is_empty()
    {
        return Err("rejected: to is empty — name who has to answer, e.g. --to ploy".into());
    }
    if row.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err("rejected: title is empty — drop --title or name the headline".into());
    }
    if row.revisit.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err(
            "rejected: revisit is empty — drop --revisit or name a date (YYYY-MM[-DD]) or text"
                .into(),
        );
    }
    if !crate::is_work(&row.kind) && row.urgent_value().is_some() {
        return Err(
            "rejected: urgent is for issues and todos — file it as one of those or drop --urgent"
                .into(),
        );
    }
    if row.urgent.is_some_and(|u| !u.is_finite()) {
        return Err("rejected: urgent must be a finite number".into());
    }
    check_common(row, cfg)
}

/// Check a close row before it is written.
pub fn validate_close(row: &Row, cfg: &Config) -> Result<(), String> {
    if row.reference.as_deref().is_none_or(|r| r.trim().is_empty()) {
        return Err("rejected: close needs the id of the row it closes".into());
    }
    check_common(row, cfg)
}

/// Check an alias (`moved`) row before it is written — what `fael mv` appends.
pub fn validate_alias(row: &Row, cfg: &Config) -> Result<(), String> {
    if !row.kind.is_empty() {
        return Err(
            "rejected: an alias row carries no kind — it only says where a path moved".into(),
        );
    }
    if !row.files.is_empty() {
        return Err(
            "rejected: an alias row carries no files — it only says where a path moved".into(),
        );
    }
    if row.reference.is_some() {
        return Err(
            "rejected: an alias row closes nothing — it only says where a path moved".into(),
        );
    }
    let pair = row
        .extra
        .get("moved")
        .and_then(|m| m.as_object())
        .and_then(|m| Some((m.get("from")?.as_str()?, m.get("to")?.as_str()?)));
    let Some((from, to)) = pair else {
        return Err(
            "rejected: alias needs moved.from and moved.to strings — write it with `fael mv <old> <new>`"
                .into(),
        );
    };
    if from.trim().is_empty() || to.trim().is_empty() {
        return Err("rejected: alias from and to must both be named".into());
    }
    if from == to {
        return Err(format!(
            "rejected: {from:?} is already itself — `fael mv` needs two different paths"
        ));
    }
    for f in [from, to] {
        if !canonical(f) {
            return Err(format!(
                "rejected: alias entry {f:?} is not repo-relative — write it like src/auth.rs (no ./, .., absolute path or \\); `fael mv` normalises this for you"
            ));
        }
    }
    check_common(row, cfg)
}

/// Check a restore (`restores`) row before it is written — what `fael
/// restore` appends. A carrier by design: no kind, no files, closes nothing,
/// and it names exactly one supersede edge by its superseder. Whether that
/// edge exists and is still active is decided against the log in `restore_row`,
/// not here.
pub fn validate_restore(row: &Row, cfg: &Config) -> Result<(), String> {
    if !row.kind.is_empty() {
        return Err(
            "rejected: a restore row carries no kind — it only reverts a supersede edge".into(),
        );
    }
    if !row.files.is_empty() {
        return Err(
            "rejected: a restore row carries no files — it only reverts a supersede edge".into(),
        );
    }
    if row.reference.is_some() {
        return Err(
            "rejected: a restore row closes nothing — it only reverts a supersede edge".into(),
        );
    }
    if row.restores.as_deref().is_none_or(|e| e.trim().is_empty()) {
        return Err(
            "rejected: restore needs the id of the superseding row — write it with `fael restore <id>`"
                .into(),
        );
    }
    check_common(row, cfg)
}

/// Check a bump event (`fael bump`, `fael claim`) before it is written: a
/// carrier — no kind, no files, closes and restores nothing — naming the row
/// it moves. Whether that row is open is decided in `bump_row`.
pub fn validate_bump(row: &Row, cfg: &Config) -> Result<(), String> {
    if !row.kind.is_empty() || !row.files.is_empty() {
        return Err(
            "rejected: a bump row carries no kind and no files — it only moves a row".into(),
        );
    }
    if row.reference.is_some() || row.restores.is_some() {
        return Err(
            "rejected: a bump row closes and restores nothing — it only moves a row".into(),
        );
    }
    if row.bumps.as_deref().is_none_or(|e| e.trim().is_empty()) {
        return Err("rejected: bump needs the id of the row it moves — `fael bump <id>`".into());
    }
    if row.urgent.is_some_and(|u| !u.is_finite()) {
        return Err("rejected: urgent must be a finite number".into());
    }
    check_common(row, cfg)
}

fn check_common(row: &Row, cfg: &Config) -> Result<(), String> {
    if row.text.trim().is_empty() {
        return Err("rejected: text is required — write it so it stands alone months later".into());
    }
    let line = row.to_line();
    // `fh` is fael's own stamp, not the author's text — it never counts toward
    // the cap, so a row that fit before still fits and a bump can't fail on it
    let size = match row.file_hashes() {
        Some(_) => {
            let mut bare = row.clone();
            bare.extra.remove("fh");
            bare.to_line().len()
        }
        None => line.len(),
    };
    let (limit, fix) = match is_handoff(row) {
        true => (
            HANDOFF_BYTES_MAX,
            "move the long part to a file: fael handoff save … --attach <path>",
        ),
        false => (
            cfg.row_bytes.min(ROW_BYTES_MAX),
            "trim the text or split it into rows",
        ),
    };
    if size > limit {
        return Err(format!(
            "rejected: row is {size} bytes, limit is {limit} — {fix}"
        ));
    }
    if let Some(what) = secret(&line) {
        return Err(format!(
            "rejected: looks like a secret ({what}) — remove it, the log lives in git"
        ));
    }
    Ok(())
}

/// The canonical form `validate` accepts: an anchor, or `/`-separated segments with no
/// empty, `.` or `..` segment, no `\\` and no leading `/` or drive.
fn canonical(f: &str) -> bool {
    anchor(f).map_or_else(
        || {
            !f.contains('\\')
                && !absolute(f)
                && f.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
        },
        |r| !r.trim().is_empty(),
    )
}

fn absolute(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with('/')
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/')
}

/// Turn what a client sent into repo-relative paths — the one normalisation every adapter uses
/// before `add`, so CLI, MCP and hooks can't drift apart. `cwd` and `root` are absolute;
/// a relative entry is read from `cwd`. Anchors pass through. Outside the repo = `Err`.
// ponytail: lexical only — a symlinked root (/tmp vs /private/tmp) must be passed already resolved
pub fn normalize_files(files: &[String], cwd: &Path, root: &Path) -> Result<Vec<String>, String> {
    let slash = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let root_s = slash(root);
    let root_segs: Vec<&str> = root_s.split('/').filter(|s| !s.is_empty()).collect();
    let cwd_s = slash(cwd);
    files
        .iter()
        .map(|f| {
            let f = f.trim();
            if let Some(r) = anchor(f) {
                return if r.trim().is_empty() {
                    Err(format!(
                        "rejected: anchor {f:?} has no ref — write scheme:ref, e.g. doc:pricing"
                    ))
                } else {
                    Ok(f.to_string())
                };
            }
            let p = f.replace('\\', "/");
            let full = if absolute(&p) {
                p
            } else {
                format!("{cwd_s}/{p}")
            };
            let mut segs: Vec<&str> = vec![];
            for s in full.split('/') {
                match s {
                    "" | "." => {}
                    ".." => {
                        segs.pop();
                    }
                    s => segs.push(s),
                }
            }
            match segs.strip_prefix(root_segs.as_slice()) {
                Some(rel) if !rel.is_empty() => Ok(rel.join("/")),
                _ => Err(format!(
                    "rejected: {f:?} is outside the repo ({root_s}) — name a file inside it"
                )),
            }
        })
        .collect()
}

/// Redis-style key: `:`-separated segments of `[a-z0-9._-]+`, ≤ 64 chars, lowercase only.
pub fn valid_key(k: &str) -> Result<(), String> {
    let ok = k.len() <= KEY_MAX
        && k.split(':').all(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
        });
    if ok {
        Ok(())
    } else {
        Err(format!(
            "rejected: key {k:?} — use lowercase segments [a-z0-9._-] joined by ':' (e.g. auth:session), ≤ {KEY_MAX} chars"
        ))
    }
}

/// Name of the first secret-looking token in `s` — the one check every ingress
/// (add, import, sync ingest) shares; callers report the label, never the token.
// ponytail: fixed prefix list, catches the common pasted tokens only; swap for a real scanner if one slips through
pub fn secret(s: &str) -> Option<&'static str> {
    const PREFIXES: [(&str, &str); 17] = [
        ("-----BEGIN", "private key block"),
        ("AKIA", "AWS access key"),
        ("ASIA", "AWS access key"),
        ("ghp_", "GitHub token"),
        ("gho_", "GitHub token"),
        ("ghs_", "GitHub token"),
        ("ghu_", "GitHub token"),
        ("github_pat_", "GitHub token"),
        ("glpat-", "GitLab token"),
        ("sk-ant-", "Anthropic key"),
        ("sk-proj-", "OpenAI key"),
        ("sk_live_", "Stripe key"),
        ("rk_live_", "Stripe key"),
        ("AIza", "Google API key"),
        ("xoxb-", "Slack token"),
        ("xoxp-", "Slack token"),
        ("xapp-", "Slack token"),
    ];
    if url_password(s) {
        return Some("password in a URL");
    }
    s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .find_map(|tok| {
            PREFIXES.iter().find(|(p, _)| {
                // a bare prefix word ("AKIA", "sk-") is prose, a long token after it is a secret
                tok.starts_with(p) && (tok.len() >= p.len() + 16 || *p == "-----BEGIN")
            })
        })
        .map(|(_, what)| *what)
}

/// `scheme://user:pass@host` — the `DATABASE_URL` line of a `.env`. A `$VAR`, `<pass>`
/// or `***` password is a placeholder, not a secret.
fn url_password(s: &str) -> bool {
    s.match_indices("://").any(|(i, _)| {
        let auth = s[i + 3..]
            .split(|c: char| c == '/' || c.is_whitespace() || matches!(c, '"' | '\'' | '`'))
            .next()
            .unwrap_or("");
        let Some((user, _)) = auth.rsplit_once('@') else {
            return false;
        };
        user.split_once(':')
            .is_some_and(|(_, p)| !p.is_empty() && !p.starts_with(['$', '<', '*']))
    })
}

#[cfg(test)]
mod secret_tests {
    use super::secret;

    #[test]
    fn tokens_and_url_passwords() {
        let long = "a".repeat(32);
        for (s, what) in [
            (format!("key sk_live_{long}"), "Stripe key"),
            (format!("AIza{long}"), "Google API key"),
            (format!("glpat-{long}"), "GitLab token"),
            (
                "DATABASE_URL=postgres://app:hunter2@db:5432/x".into(),
                "password in a URL",
            ),
        ] {
            assert_eq!(secret(&s), Some(what), "{s}");
        }
        for s in [
            "postgres://app@db:5432/x",
            "postgres://app:${PW}@db/x",
            "https://example.com/a:b@c",
            "see AKIA and sk_live_ in the docs",
            "http://localhost:7151/health",
        ] {
            assert_eq!(secret(s), None, "{s}");
        }
    }
}
