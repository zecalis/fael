//! Crew-owned ledger read (crate-cut, contract 5d): rows come only from
//! `fael find --json` through the ledger's own binary, never from `.fael/log`.
//! Same query vocabulary crew used from fael-core (closed, ref_state, keys…)
//! over the frozen ledger/1 row shape; `state`/`closed_why` are read, never
//! recomputed. A wrong JSON field must never read as empty — fail-open only
//! on spawn/parse failure, never on a shape mismatch.

use std::collections::{HashMap, HashSet};

use crate::ids::looks_like_id;

/// One ledger row (frozen ledger/1 subset; `fh`/`sha` must-ignore).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Row {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub ts: String,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub supersedes: Option<String>,
    #[serde(default)]
    pub follows: Option<String>,
    #[serde(default)]
    pub restores: Option<String>,
    #[serde(rename = "ref", default)]
    pub reference: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub closed_why: Option<String>,
    #[serde(default)]
    pub revisit: Option<String>,
    #[serde(default)]
    pub urgent: Option<f64>,
    #[serde(flatten, default)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Row {
    pub fn new(id: &str, kind: &str, text: &str, files: Vec<String>) -> Row {
        Row {
            id: id.into(),
            kind: kind.into(),
            text: text.into(),
            files,
            state: Some("open".into()),
            ..Default::default()
        }
    }

    pub fn is_open(&self) -> bool {
        match self.state.as_deref() {
            Some("closed") | Some("superseded") | Some("dormant") => false,
            _ => self.closed_why.is_none(),
        }
    }

    pub fn from_report(&self) -> bool {
        self.from.as_deref() == Some("report")
    }

    pub fn held(&self) -> Option<&str> {
        self.extra.get("held").and_then(|v| v.as_str())
    }

    pub fn session_text(&self) -> Option<&str> {
        self.session
            .as_deref()
            .or_else(|| self.extra.get("session").and_then(|v| v.as_str()))
    }

    pub fn session(&self) -> Option<&str> {
        self.session_text()
    }

    pub fn display_title(&self) -> String {
        if let Some(t) = self.title.as_deref() {
            let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if !t.is_empty() {
                return t;
            }
        }
        let mut lines = self.text.lines();
        let first = lines.next().unwrap_or("");
        let more_lines = lines.next().is_some();
        let one = first.split_whitespace().collect::<Vec<_>>().join(" ");
        let end = first_sentence_end(&one);
        let (head, rest) = (&one[..end], one[end..].trim());
        let first = head.split([';', '·', '—']).next().unwrap_or(head).trim();
        let first = if first.is_empty() { head.trim() } else { first };
        let words: Vec<&str> = first.split_whitespace().collect();
        if words.len() > 20 {
            format!("{} …", words[..20].join(" "))
        } else if rest.is_empty() && !more_lines && first == head.trim() {
            first.to_string()
        } else {
            format!("{first} …")
        }
    }
}

fn first_sentence_end(s: &str) -> usize {
    let mut end = s.len();
    for (i, c) in s.char_indices() {
        if matches!(c, '.' | '!' | '?') {
            let rest = &s[i + c.len_utf8()..];
            if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                end = i + c.len_utf8();
                break;
            }
        }
    }
    end
}

#[derive(Debug, Default, Clone)]
pub struct Log {
    pub rows: Vec<Row>,
    pub closes: Vec<Row>,
}

#[derive(Debug)]
pub enum Ref<'a> {
    One(&'a Row),
    Many(Vec<&'a Row>),
    Missing,
}

#[derive(Debug, Clone)]
pub struct KeyUse {
    pub key: String,
    pub count: usize,
    pub last: String,
}

#[derive(Debug, Default, Clone)]
pub struct Filter;

pub fn closed(log: &Log) -> HashSet<&str> {
    // close rows name their target by `ref`; content rows carry the list's own
    // verdict (`state`/`closed_why` from find --json, or a folded `closed`).
    let mut h: HashSet<&str> = log
        .closes
        .iter()
        .filter_map(|c| c.reference.as_deref())
        .collect();
    h.extend(
        log.rows
            .iter()
            .filter(|r| r.reference.is_none())
            .filter(|r| {
                r.closed_why.is_some()
                    || r.state.as_deref() == Some("closed")
                    || r.extra.contains_key("closed")
            })
            .map(|r| r.id.as_str()),
    );
    h
}

pub fn superseded(log: &Log) -> HashSet<&str> {
    successors(log).into_keys().collect()
}

pub fn successors(log: &Log) -> HashMap<&str, &str> {
    let rev: HashSet<&str> = log
        .rows
        .iter()
        .filter_map(|r| r.restores.as_deref())
        .collect();
    let mut out = HashMap::new();
    for r in &log.rows {
        if let Some(t) = r.supersedes.as_deref()
            && !rev.contains(r.id.as_str())
        {
            out.insert(t, r.id.as_str());
        }
    }
    out
}

pub fn keys(log: &Log, pattern: Option<&str>) -> Vec<KeyUse> {
    let mut by: HashMap<&str, (usize, &Row)> = HashMap::new();
    for r in log.rows.iter().filter(|r| {
        r.key.as_deref().is_some_and(|k| match pattern {
            None => true,
            Some(p) => glob(p, k),
        })
    }) {
        let Some(k) = r.key.as_deref() else { continue };
        let e = by.entry(k).or_insert((0, r));
        e.0 += 1;
        if r.id > e.1.id {
            e.1 = r;
        }
    }
    let mut out: Vec<KeyUse> = by
        .into_iter()
        .map(|(k, (count, r))| KeyUse {
            key: k.into(),
            count,
            last: r.ts.clone(),
        })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
    out
}

fn glob(pat: &str, s: &str) -> bool {
    if !pat.contains(['*', '?', '[']) {
        return pat == s;
    }
    let px = pat.chars().peekable();
    let sc: Vec<char> = s.chars().collect();
    let mut si = 0;
    let mut star: Option<usize> = None;
    let mut pi = 0;
    let pc: Vec<char> = px.collect();
    let mut match_i = 0;
    while si < sc.len() {
        if pi < pc.len() && (pc[pi] == '?' || pc[pi] == sc[si]) {
            pi += 1;
            si += 1;
        } else if pi < pc.len() && pc[pi] == '*' {
            star = Some(pi);
            match_i = si;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            match_i += 1;
            si = match_i;
        } else {
            return false;
        }
    }
    while pi < pc.len() && pc[pi] == '*' {
        pi += 1;
    }
    pi == pc.len()
}

pub fn ref_state<'a>(log: &'a Log, tok: &str) -> Ref<'a> {
    resolve_identity(log, tok)
}

fn resolve_identity<'a>(log: &'a Log, input: &str) -> Ref<'a> {
    let t = input.trim();
    if t.is_empty() {
        return Ref::Missing;
    }
    // content rows decide first (a close row or carrier never turns a unique
    // content prefix into Many); then carriers, then closes — union scope.
    let up = t.to_uppercase();
    let carrier = |r: &&Row| r.kind.is_empty() && r.files.is_empty();
    let mut hits: Vec<&Row> = log
        .rows
        .iter()
        .filter(|r| !carrier(r))
        .filter(|r| r.id.to_uppercase().starts_with(&up))
        .collect();
    if hits.is_empty() {
        hits = log
            .rows
            .iter()
            .filter(carrier)
            .filter(|r| r.id.to_uppercase().starts_with(&up))
            .collect();
    }
    if hits.is_empty() {
        hits = log
            .closes
            .iter()
            .filter(|r| r.id.to_uppercase().starts_with(&up))
            .collect();
    }
    match hits.len() {
        0 => Ref::Missing,
        1 => Ref::One(hits[0]),
        _ => Ref::Many(hits),
    }
}

pub fn resolve_row<'a>(log: &'a Log, prefix: &str) -> Result<&'a Row, String> {
    match resolve_identity(log, prefix) {
        Ref::One(r) => Ok(r),
        Ref::Many(v) => Err(format!(
            "rejected: id {prefix:?} matches {} rows ({}) — use more characters",
            v.len(),
            v.iter()
                .take(5)
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
        Ref::Missing => Err(format!(
            "rejected: no row with id {prefix:?} — copy the id from fael find (this session's output, never from memory)"
        )),
    }
}

/// Open rows, log order — what `issues()` gates on.
pub fn find<'a>(log: &'a Log, _f: &Filter) -> Vec<&'a Row> {
    log.rows.iter().filter(|r| r.is_open()).collect()
}

pub fn id_tokens(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = vec![];
    for tok in text.split_whitespace() {
        let t = tok.trim_matches(|c: char| !c.is_alphanumeric());
        if t.is_empty() || !looks_like_id(t) {
            continue;
        }
        if !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t);
        }
    }
    out
}

pub fn names_key(prompt: &str, key: &str) -> bool {
    let lc = key.to_ascii_lowercase();
    let p = prompt.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = p[at..].find(&lc) {
        let i = at + i;
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
        if edge(p[..i].chars().next_back()) && edge(p[i + lc.len()..].chars().next()) {
            return true;
        }
        at = i + lc.len();
    }
    false
}

pub fn is_anchor(f: &str) -> bool {
    if f.contains("://") || !f.contains(':') {
        return false;
    }
    let scheme = f.split(':').next().unwrap_or("");
    scheme.len() >= 2
        && scheme.as_bytes()[0].is_ascii_lowercase()
        && scheme
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'+' | b'.' | b'-'))
}
