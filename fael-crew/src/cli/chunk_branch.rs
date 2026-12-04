//! Fresh-start branch preparation (plan start-begins): cut an owned branch from
//! `origin/HEAD` (or a stack partner tip) when the checkout cannot carry the run.
//! Never deletes, resets, stashes or rebases; a failed switch leaves checkout,
//! index and files alone and writes no run. Core runs no git write.

use crate::Repo;
use fael_crew::{Here, Start, Started, Store};
use std::path::Path;

/// The cut to restore on a later failure: (new branch, new base, prior branch).
pub(crate) type Cut = Option<(String, String, Option<String>)>;

/// The branch's upstream is `[gone]`: its remote branch was deleted (a PR merged
/// or closed). A fresh branch cut from the base is not gone.
pub(crate) fn upstream_gone(root: &Path, branch: &str) -> bool {
    let r = format!("refs/heads/{branch}");
    crate::git(root, &["for-each-ref", "--format=%(upstream:track)", &r]).as_deref()
        == Some("[gone]")
}

/// `origin/HEAD`'s branch name (`origin/main` → `main`). None = no remote head.
fn trunk_name(root: &Path) -> Option<String> {
    crate::git(root, &["rev-parse", "--abbrev-ref", "origin/HEAD"])
        .and_then(|h| h.strip_prefix("origin/").map(str::to_string))
}

/// Fetch first (fail-open), then the base to cut from. None = no resolvable base.
fn base_ref(root: &Path) -> Option<String> {
    let _ = fael_crew::gitx::git_cmd()
        .args(["fetch", "--prune", "--quiet"])
        .current_dir(root)
        .output();
    crate::git(root, &["rev-parse", "--verify", "origin/HEAD"]).map(|_| "origin/HEAD".to_string())
}

/// Does `refs/heads/<name>` exist here?
fn branch_exists(root: &Path, name: &str) -> bool {
    crate::git(
        root,
        &["rev-parse", "--verify", &format!("refs/heads/{name}")],
    )
    .is_some()
}

/// Keep letters, digits and `-_/.`; anything else becomes `-`. Empty = caller falls back.
fn sanitize(s: &str) -> String {
    let mut o: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    while o.starts_with('/') || o.starts_with('.') {
        o.remove(0);
    }
    while o.ends_with('/') || o.ends_with('.') || o.ends_with('-') {
        o.pop();
    }
    o
}

/// Branch name from the chunk label, else a `uid` prefix. Collision suffixes later.
fn candidate_name(label: Option<&str>, uid: &str) -> String {
    if let Some(l) = label.map(sanitize).filter(|l| !l.is_empty()) {
        return l;
    }
    format!("chunk-{}", uid[..8.min(uid.len())].to_lowercase())
}

/// First free name from `base`, then `base-2`, `base-3`, …
fn unique_name(root: &Path, base: &str) -> String {
    if !branch_exists(root, base) {
        return base.to_string();
    }
    for n in 2..1000 {
        let c = format!("{base}-{n}");
        if !branch_exists(root, &c) {
            return c;
        }
    }
    format!("{base}-{}", fael_crew::ids::ulid()[..8].to_lowercase())
}

/// Run git, returning stderr on failure for the actionable retry line.
fn git_switch(root: &Path, args: &[&str]) -> Result<(), String> {
    let o = fael_crew::gitx::git_cmd()
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("git {} failed: {e}", args.join(" ")))?;
    match o.status.code() == Some(0) {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
    }
}

/// Cut an owned branch when the checkout cannot carry the run. Returns the new
/// `(branch, base_sha)` — or `None` when the checkout is already keepable and
/// nothing changed. Live seats are never cut past: the caller checks those first.
pub(crate) fn prepare(
    store: &fael_crew::Store,
    root: &Path,
    uid: &str,
    worktree: &str,
    here_branch: Option<&str>,
    stack_tip: Option<&str>,
    stack_ok: bool,
) -> Result<Option<(String, String)>, String> {
    // cheap keep checks first: no base needed when nothing must be cut.
    if let Some(b) = here_branch {
        let owned = store
            .branch_owner(uid, worktree, b)
            .ok()
            .flatten()
            .is_some();
        let trunk = trunk_name(root).as_deref() == Some(b);
        let gone = upstream_gone(root, b);
        if !owned && !trunk && !gone {
            // at-base (or stack-ancestry) check needs a base — without one, keep
            // fail-open: cutting is impossible anyway, and the run records HEAD.
            let base_opt = match stack_tip {
                Some(t) => Some(t.to_string()),
                None => base_ref(root),
            };
            match base_opt {
                None => return Ok(None),
                Some(base) => {
                    let base_sha = crate::git(root, &["rev-parse", &base]);
                    if stack_ok
                        || base_sha.as_deref() == crate::git(root, &["rev-parse", b]).as_deref()
                    {
                        return Ok(None);
                    }
                }
            }
        }
    }
    let base = match stack_tip {
        Some(t) => t.to_string(),
        None => base_ref(root).ok_or_else(|| format!(
            "rejected: cannot cut a fresh branch in {worktree} — origin/HEAD does not resolve (fetch failed or no remote); try `git remote -v` and `git fetch origin`, then `fael chunk start {uid}` again"
        ))?,
    };
    let base_sha = crate::git(root, &["rev-parse", &base]).ok_or_else(|| format!(
        "rejected: cannot resolve base {base} in {worktree}; try `git fetch origin`, then `fael chunk start {uid}` again"
    ))?;
    // an unused caller-created branch at the base (a failed cut's leftover, or a
    // branch the agent cut by hand): switch to it instead of piling suffixes.
    let label = store.show(uid).ok().and_then(|b| b.label);
    let mut name = candidate_name(label.as_deref(), uid);
    if branch_exists(root, &name)
        && here_branch != Some(name.as_str())
        && trunk_name(root).as_deref() != Some(name.as_str())
        && !upstream_gone(root, &name)
        && store
            .branch_owner(uid, worktree, &name)
            .ok()
            .flatten()
            .is_none()
        && crate::git(root, &["rev-parse", &name]).as_deref() == Some(base_sha.as_str())
    {
        git_switch(root, &["switch", &name]).map_err(|e| {
            format!(
                "rejected: cannot switch to {name} in {worktree} ({e}) — your edits stay where they are, no run started; try `git status`, then `fael chunk start {uid}` again"
            )
        })?;
        return Ok(Some((name, base_sha)));
    }
    name = unique_name(root, &candidate_name(label.as_deref(), uid));
    git_switch(root, &["switch", "-c", &name, &base]).map_err(|e| {
        let why = match e.is_empty() {
            true => "git refused the switch".to_string(),
            false => e,
        };
        format!(
            "rejected: cannot cut {name} from {base} in {worktree} ({why}) — checkout, index and files unchanged, no run started; try `git status`, then `fael chunk start {uid}` again"
        )
    })?;
    let sha = crate::git(root, &["rev-parse", "HEAD"]).unwrap_or(base_sha);
    Ok(Some((name, sha)))
}

/// Fresh starts cut an owned branch before the run row: a live seat refuses
/// first (no checkout change); a branch seat or gone upstream cuts anew.
/// Pair joins the partner's seat and --no-worktree takes no slot: no git here.
/// Returns the effective branch plus the cut to restore on a later failure.
pub(crate) fn ensure_seat(
    store: &Store,
    root: &Path,
    uid: &str,
    here: &Here,
    o: &mut Start,
) -> Result<(Option<String>, Cut), String> {
    let pair = o.joint == Some(fael_crew::Joint::Pair);
    let mut cut: Cut = None;
    let mut here_branch = here.branch.map(String::from);
    if o.no_worktree || pair {
        return Ok((here_branch, cut));
    }
    let live = store
        .live_blockers(uid, here.worktree, o.session.as_deref(), &o.stale)
        .unwrap_or_default();
    // same-session resume keeps the recorded seat (even when gone): no cut.
    let resume = store
        .is_resume(uid, o.session.as_deref(), here.worktree, here.branch)
        .unwrap_or(false);
    if !live.is_empty() || resume {
        return Ok((here_branch, cut));
    }
    let stack_tip = match o.joint {
        Some(fael_crew::Joint::Stack) => o
            .with
            .iter()
            .flat_map(|w| w.split(','))
            .map(str::trim)
            .find(|w| !w.is_empty())
            .and_then(|k| store.live_branch(k).ok().flatten()),
        _ => None,
    };
    let stack_ok = o.joint != Some(fael_crew::Joint::Stack)
        || (!o.stack_contains.is_empty() && o.stack_contains.iter().all(|b| *b));
    // a stack without a live tip fails in the gate below: no cut past it.
    let need_tip = o.joint != Some(fael_crew::Joint::Stack) || stack_tip.is_some();
    if !need_tip {
        return Ok((here_branch, cut));
    }
    match prepare(
        store,
        root,
        uid,
        here.worktree,
        here.branch,
        stack_tip.as_deref(),
        stack_ok,
    )? {
        None => {}
        Some((b, s)) => {
            cut = Some((b.clone(), s.clone(), here.branch.map(String::from)));
            here_branch = Some(b.clone());
            o.base = Some(s);
            // the cut branch is fresh from the base: no gone upstream.
            o.here_branch_gone = upstream_gone(root, &b);
        }
    }
    Ok((here_branch, cut))
}

/// `--as stack`: per `--with` partner, whether the caller's HEAD already contains the
/// partner's live branch tip (`merge-base --is-ancestor`). The store enforces the
/// result; this only reads git, never the clash gate.
pub(crate) fn stack_contains(
    store: &Store,
    r: &Repo,
    with: &[String],
    head: Option<&str>,
) -> Result<Vec<bool>, String> {
    let mut out = Vec::new();
    let expanded = with
        .iter()
        .flat_map(|w| w.split(','))
        .map(str::trim)
        .filter(|w| !w.is_empty());
    for key in expanded {
        let branch = store.live_branch(key)?;
        let tip = branch
            .as_deref()
            .and_then(|b| crate::git(&r.root, &["rev-parse", b]));
        let ok = match (tip, head) {
            (Some(t), Some(h)) => {
                crate::board::git_output(&r.root, &["merge-base", "--is-ancestor", &t, h])
                    .is_some_and(|(code, _)| code == Some(0))
            }
            _ => false,
        };
        out.push(ok);
    }
    Ok(out)
}

/// The joint handshake line plus the mode's seating rule (pair/lane/stack/follow).
pub(crate) fn say_joint(o: &Start, st: &Started, store: &Store, here: &Here) -> Result<(), String> {
    let (Some(j), false) = (o.joint, o.with.is_empty()) else {
        return Ok(());
    };
    let ws = o.with.join(",");
    println!("joint {} with {ws} (run {})", j.as_str(), st.run);
    if j == fael_crew::Joint::Pair {
        println!(
            "pair: work in {}'s worktree and branch (your seat {} freed)",
            o.with.first().map(String::as_str).unwrap_or("?"),
            here.worktree
        );
    }
    if j == fael_crew::Joint::Lane {
        // issue 01M5Y6H4: the lane rules said when a lane is seated, not at first start
        println!(
            "{}",
            fael_crew::workitems::LANE_LINE.replace("<R>", &st.run)
        );
    }
    if j == fael_crew::Joint::Stack {
        println!(
            "{}",
            fael_crew::workitems::STACK_LINE.replace("<R>", &st.run)
        );
        println!(
            "stack: your PR merges after {} — land it first, then rebase yours onto it",
            o.with.join(",")
        );
    }
    if j == fael_crew::Joint::Follow {
        for w in &o.with {
            print!("{}", store.follow_text(w)?);
        }
    }
    Ok(())
}
