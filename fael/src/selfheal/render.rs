//! Renderer: Verdict → Heal (chunk 1 of PLAN-fael-selfheal-verdict).
//!
//! Every string below is byte-identical to what the if-chain printed —
//! chunk 1 separated the words from the decision without changing one byte.
//! Chunk 3 wraps cross-key acts in `CrossKey`: the inner lines print as one
//! `warning:` line, as info, or not at all, per `[selfheal] cross_key` — the
//! "also kept" trailer always stays info, so one add counts at most one ask.

use super::decide::Verdict;
use crate::core;

/// What self-heal decided: the supersedes value core should resolve (a
/// caller's flag only when it resolves to nothing — (d) then replaces it),
/// the provenance `write` stamps as `decision_source`, plus info lines.
pub(crate) struct Heal {
    pub supersedes: Option<String>,
    pub source: Option<String>,
    pub notes: Vec<String>,
}

pub(crate) fn render(
    v: &Verdict,
    row: &core::Row,
    _st: &core::Stamp,
    w: &core::Abbrev,
    flag: Option<&str>,
    cross: core::CrossKey,
) -> Heal {
    let short = |id: &str| w.short(id).to_string();
    let k = row.key.as_deref().unwrap_or_default();
    match v {
        Verdict::FlagPassthrough | Verdict::FlagUnresolved => Heal {
            supersedes: flag.map(String::from),
            source: None,
            notes: vec![],
        },
        Verdict::FlagRescued { target } => Heal {
            supersedes: Some(target.clone()),
            source: None,
            notes: vec![format!(
                "--supersedes {:?} matched nothing; used {} from the text",
                flag.unwrap_or_default(),
                short(target)
            )],
        },
        Verdict::TextAct { target, also } => {
            let mut notes = vec![format!("superseded {} (id in the text)", short(target))];
            also_line(also, w, &mut notes);
            Heal {
                supersedes: Some(target.clone()),
                source: None,
                notes,
            }
        }
        Verdict::TextHold { targets } => kept(format!(
            "open rows {} are named in the text — kept all; pass --supersedes <id> to replace one",
            id_list(targets, w)
        )),
        Verdict::KeyAct { target, kind, also } => {
            let mut notes = vec![format!(
                "superseded {} (open {kind}, same key {k})",
                short(target)
            )];
            also_line(also, w, &mut notes);
            Heal {
                supersedes: Some(target.clone()),
                source: None,
                notes,
            }
        }
        Verdict::KeyIssueKept { targets } => kept(format!(
            "open issue {} uses key {k} — kept open (a different finding)",
            id_list(targets, w)
        )),
        Verdict::KeyOtherWriter { target, kind } => kept(format!(
            "open {kind} {} uses key {k} (another writer) — kept open",
            short(target)
        )),
        Verdict::KeyKept { target, kind, why } => kept(format!(
            "open {kind} {} uses key {k} ({why}) — kept open; pass --supersedes <id> to replace it",
            short(target)
        )),
        Verdict::KeyMany { targets } => kept(format!(
            "open rows {} already use key {k} — kept all; pass --supersedes <id> to replace one",
            id_list(targets, w)
        )),
        Verdict::KeyBurst { target, kind } => kept(format!(
            "open {kind} {} already uses key {k} — filed a moment ago, kept both; pass --supersedes <id> to replace it",
            short(target)
        )),
        Verdict::FilesMany { targets } => kept(format!(
            "open notes {} overlap these files — kept all; pass --supersedes <id> to replace one",
            id_list(targets, w)
        )),
        Verdict::CrossKey { inner, old, new } => {
            expose(render(inner, row, _st, w, flag, cross), old, new, cross)
        }
        Verdict::Noop => Heal {
            supersedes: None,
            source: None,
            notes: vec![],
        },
    }
}

/// A self-heal supersede names what it replaced and how to undo it (a row on
/// the same key can be another topic): only fael's own line — a caller's flag chose.
pub(super) fn name_the_replaced(log: &core::Log, w: &core::Abbrev, h: &mut Heal) {
    let (Some(t), Some(first)) = (h.supersedes.as_deref(), h.notes.first_mut()) else {
        return;
    };
    if let Some(old) = log.rows.iter().find(|r| r.id == t)
        && first.starts_with("superseded ")
    {
        first.push_str(&format!(
            " — was \"{}\"; wrong one? fael restore {}",
            old.display_title(),
            w.short(t)
        ));
    }
}

impl Verdict {
    /// Stable machine name for dry runs — one per variant. CrossKey unwraps
    /// to the inner act; the `:cross-key` source carries the move.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Verdict::FlagPassthrough => "FlagPassthrough",
            Verdict::FlagRescued { .. } => "FlagRescued",
            Verdict::FlagUnresolved => "FlagUnresolved",
            Verdict::TextAct { .. } => "TextAct",
            Verdict::TextHold { .. } => "TextHold",
            Verdict::KeyAct { .. } => "KeyAct",
            Verdict::KeyIssueKept { .. } => "KeyIssueKept",
            Verdict::KeyOtherWriter { .. } => "KeyOtherWriter",
            Verdict::KeyMany { .. } => "KeyMany",
            Verdict::KeyBurst { .. } => "KeyBurst",
            Verdict::KeyKept { .. } => "KeyKept",
            Verdict::FilesMany { .. } => "FilesMany",
            Verdict::CrossKey { inner, .. } => inner.name(),
            Verdict::Noop => "Noop",
        }
    }

    /// The single row this verdict acts on, if any — what `heal` supersedes.
    pub(crate) fn target(&self) -> Option<&str> {
        match self {
            Verdict::FlagRescued { target }
            | Verdict::TextAct { target, .. }
            | Verdict::KeyAct { target, .. }
            | Verdict::KeyOtherWriter { target, .. }
            | Verdict::KeyKept { target, .. } => Some(target),
            Verdict::CrossKey { inner, .. } => inner.target(),
            _ => None,
        }
    }
}

/// A hold or kept-open: files the row, touches nothing, one info line.
fn kept(note: String) -> Heal {
    Heal {
        supersedes: None,
        source: None,
        notes: vec![note],
    }
}

/// Cross-key exposure (chunk 3): the inner act stands under every mode —
/// Warn prefixes its first line as the one `warning:` of this add (the
/// also-kept trailer stays info, so one add counts at most one ask), Info
/// keeps the lines, Off clears them.
fn expose(mut h: Heal, old: &str, new: &str, cross: core::CrossKey) -> Heal {
    match cross {
        core::CrossKey::Warn => {
            if let Some(first) = h.notes.first_mut() {
                *first = format!("warning: {first} — key {old} → {new}");
            }
        }
        core::CrossKey::Info => {}
        core::CrossKey::Off => h.notes.clear(),
    }
    h
}

/// The "also overlaps" trailer after an act on a note — absent when no other
/// note overlaps, so single-match acts print exactly one line.
fn also_line(also: &[String], w: &core::Abbrev, out: &mut Vec<String>) {
    if !also.is_empty() {
        out.push(format!(
            "note {} also overlaps these files — kept open",
            id_list(also, w)
        ));
    }
}

/// Up to 5 ids shortened by `w` (`core::abbrev`), then `(+N more)`. Never a
/// fixed `[..8]`: a ULID's leading characters are its millisecond timestamp, so
/// rows written in the same second share them and `--supersedes <prefix>`
/// would be ambiguous — `Abbrev::short` lengthens a prefix until it is unique.
/// Sorted before the cut, so *which* five print never depends on log order.
fn id_list(ids: &[String], w: &core::Abbrev) -> String {
    let mut s: Vec<&str> = ids.iter().map(|id| w.short(id)).collect();
    s.sort_unstable();
    let n = ids.len();
    s.truncate(5);
    let mut out = s.join(", ");
    if n > 5 {
        out.push_str(&format!(" (+{} more)", n - 5));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// More than five targets: *which* five print must not follow log order —
    /// the invariant the property tests cannot reach (their scenes hold ≤4 rows).
    #[test]
    fn id_list_cut_is_order_independent() {
        let ids: Vec<String> = (0..6).map(|i| format!("01{:024}", i)).collect();
        let rows: Vec<core::Row> = ids
            .iter()
            .map(|id| {
                let mut r = core::Row::new("me", "issue", "t", vec![]);
                r.id = id.clone();
                r
            })
            .collect();
        let w = core::abbrev(&core::Log {
            rows,
            ..Default::default()
        });
        let mut rev = ids.clone();
        rev.reverse();
        assert_eq!(id_list(&ids, &w), id_list(&rev, &w));
    }
}
