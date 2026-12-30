//! Which rows a session start hands over: this branch's hand-offs, the rows `to`
//! the reader, a few `to` its agent client, and a count of what was left out.

use crate::core;

/// The most rows addressed to an agent client one session start lists. Every
/// session of that client starts with them, so they stay few (01MB1V6A: 30
/// `--to claude` todos rode on every start).
const CLIENT_ROWS: usize = 3;

/// The rows session start hands over, ranked: open hand-offs (`:handoff`
/// key) of this branch's work — filed on the start branch or carrying a
/// Focus key — then open rows `to` this reader, then a few `to` its agent
/// client; the flag says the first row is a hand-off. `client` is the agent's
/// own name (`opencode`, `codex`, `claude`): a row `--to opencode` reaches the
/// OpenCode sessions in the repo, whoever runs them. The text counts the
/// client's rows left out (`client_rows`), empty when none was.
pub(super) fn start_rows<'a>(
    all: &[&'a core::Row],
    f: &core::Focus,
    reader: &str,
    client: Option<&str>,
    ab: &core::Abbrev,
) -> (Vec<&'a core::Row>, bool, String) {
    let handoff = |r: &core::Row| {
        core::is_handoff(r)
            && (r.key.as_deref().is_some_and(|k| f.keys.contains(k))
                || (r.branch().is_some() && r.branch() == f.branch.as_deref()))
    };
    let mine = |r: &core::Row| r.to_who().is_some_and(|t| core::to_matches(t, reader));
    let rank = |rows: Vec<&'a core::Row>| core::ranked(rows, Some(reader), |_| 0, core::fresh_ts);
    let (mut out, others): (Vec<_>, Vec<_>) = all.iter().copied().partition(|r| handoff(r));
    out = rank(out);
    let lead = !out.is_empty();
    let (own, others): (Vec<_>, Vec<_>) = others.into_iter().partition(|r| mine(r));
    out.extend(rank(own));
    let (few, rest) = client.map_or_else(Default::default, |c| client_rows(others, c, ab));
    out.extend(few);
    (out, lead, rest)
}

/// The rows of `rows` addressed to the agent client `client` that a start
/// lists: urgent first, then newest whatever the kind — a row just handed over
/// must not sit behind older todos — up to `CLIENT_ROWS`. A todo nobody touched
/// for days is only counted: listed, it would read as work still to do.
fn client_rows<'a>(
    rows: Vec<&'a core::Row>,
    client: &str,
    ab: &core::Abbrev,
) -> (Vec<&'a core::Row>, String) {
    let now = core::now_ms() as i64;
    let (mut old, live): (Vec<_>, Vec<_>) = rows
        .into_iter()
        .filter(|r| r.to_who().is_some_and(|t| t.eq_ignore_ascii_case(client)))
        .partition(|r| core::row_untouched(r, now).is_some());
    let newest = |r: &core::Row| usize::MAX - core::fresh_ts(r).max(0) as usize;
    let mut few = core::ranked(live, None, newest, core::fresh_ts);
    let more = few.split_off(few.len().min(CLIENT_ROWS));
    let mut rest = String::new();
    if !more.is_empty() {
        let kinds: std::collections::BTreeSet<String> = more
            .iter()
            .map(|r| format!("fael find --kind {}", r.kind))
            .collect();
        rest.push_str(&format!(
            "fael: +{} more to {client} — {}\n",
            more.len(),
            Vec::from_iter(kinds).join(" · ")
        ));
    }
    if !old.is_empty() {
        // the oldest first: each closed or bumped one makes room for the next
        old.sort_by_key(|r| core::fresh_ts(r));
        let ids: Vec<&str> = old
            .iter()
            .take(CLIENT_ROWS)
            .map(|r| ab.short(&r.id))
            .collect();
        rest.push_str(&format!(
            "fael: {} todo{} to {client} untouched {}+ days, may be done already — check the oldest, then fael close or bump: fael find {}\n",
            old.len(),
            if old.len() == 1 { "" } else { "s" },
            core::RECHECK_DAYS,
            ids.join(" ")
        ));
    }
    (few, rest)
}
