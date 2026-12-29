//! The body of a hand-off row: the text, then up to two trailing sections
//! `fael handoff save` writes and `fael handoff start` reads back (decision
//! product:handoff-start). Plain lines, so `find <id>` and the vault read well:
//!
//! ```text
//! <text>
//!
//! START:
//! - a step the next session does first
//!
//! ATTACHED <bundle>:
//! - a file name under <journal>/handoff/<bundle>/
//! ```
//!
//! Only the tail is read, so headers inside the text stay text. A row can
//! arrive by sync from another writer: a bundle or name read here is checked
//! before anything joins it to a path.

/// A body split back into its parts.
#[derive(Debug, Default, PartialEq)]
pub struct Sections {
    /// The text without the trailing sections.
    pub body: String,
    pub start: Vec<String>,
    /// The bundle id, when it is safe to use as one path component.
    pub bundle: Option<String>,
    /// Attached file names; empty when the section is not safe.
    pub files: Vec<String>,
    /// An `ATTACHED` section was there and was ignored as unsafe.
    pub bad_attached: bool,
}

/// One line of a section: no break or control character can forge another.
pub fn one_line(s: &str) -> bool {
    !s.chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

/// A bare file name on every platform: no separator, drive or stream `:`,
/// `.`/`..`, edge space or trailing dot.
pub fn plain_name(s: &str) -> bool {
    !s.is_empty()
        && one_line(s)
        && s.trim() == s
        && !s.ends_with('.')
        && !s.contains(['/', '\\', ':'])
}

/// A bundle id is a ULID, so one path component.
pub fn bundle_id(s: &str) -> bool {
    s.len() == 26 && crate::looks_like_id(s)
}

fn attached_header(line: &str) -> Option<&str> {
    let tok = line.strip_prefix("ATTACHED ")?.strip_suffix(':')?;
    (!tok.is_empty() && !tok.contains(char::is_whitespace)).then_some(tok)
}

/// Is this line fael's `ATTACHED <bundle>:` header — a path name, not a
/// citation of a row.
pub(crate) fn is_bundle_line(line: &str) -> bool {
    attached_header(line.trim_end()).is_some_and(bundle_id)
}

/// `text` plus the sections; an empty one is left out.
pub fn compose(text: &str, start: &[String], attached: Option<(&str, &[String])>) -> String {
    let mut out = text.trim_end().to_string();
    let items = |v: &[String]| v.iter().map(|s| format!("\n- {s}")).collect::<String>();
    if !start.is_empty() {
        out += &format!("\n\nSTART:{}", items(start));
    }
    if let Some((bundle, files)) = attached
        && !files.is_empty()
    {
        out += &format!("\n\nATTACHED {bundle}:{}", items(files));
    }
    out
}

/// Cut one `<header>` + `- item` block off the end of `lines`.
fn tail<'a, T>(
    lines: &mut Vec<&'a str>,
    header: impl Fn(&'a str) -> Option<T>,
) -> Option<(T, Vec<String>)> {
    let first = lines.len()
        - lines
            .iter()
            .rev()
            .take_while(|l| l.starts_with("- "))
            .count();
    if first == lines.len() || first == 0 {
        return None;
    }
    let head = header(lines[first - 1])?;
    let items = lines[first..].iter().map(|l| l[2..].to_string()).collect();
    lines.truncate(first - 1);
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    Some((head, items))
}

/// Read a row's text back into its parts.
pub fn split(text: &str) -> Sections {
    let mut lines: Vec<&str> = text.trim_end().lines().collect();
    let mut out = Sections::default();
    if let Some((tok, files)) = tail(&mut lines, attached_header) {
        out.bundle = bundle_id(tok).then(|| tok.to_string());
        if out.bundle.is_some() && files.iter().all(|f| plain_name(f)) {
            out.files = files;
        } else {
            out.bad_attached = true;
        }
    }
    if let Some(((), start)) = tail(&mut lines, |l| (l == "START:").then_some(())) {
        out.start = start;
    }
    out.body = lines.join("\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: &str = "01J8ZQ3K4MNPQRSTVWXYZ01234";

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn composes_and_splits_back() {
        let (start, files) = (v(&["remove x", "- dash"]), v(&["a b,c.png"]));
        let text = compose("NEXT: go\nSTART: inline", &start, Some((B, &files)));
        let s = split(&text);
        assert_eq!(s.body, "NEXT: go\nSTART: inline");
        assert_eq!((s.start, s.files), (start, files));
        assert_eq!(s.bundle.as_deref(), Some(B));
        assert!(!s.bad_attached);
        assert_eq!(compose("t", &[], None), "t");
    }

    #[test]
    fn the_last_trailing_section_wins() {
        let text = compose("t\n\nSTART:\n- old", &v(&["new"]), None);
        let s = split(&text);
        assert_eq!(s.start, ["new"]);
        assert_eq!(s.body, "t\n\nSTART:\n- old");
        let mid = split("t\nSTART:\n- x\nmore");
        assert!(mid.start.is_empty());
    }

    #[test]
    fn unsafe_attached_sections_are_ignored() {
        for name in ["../x", "a/b", r"a\b", r"C:x", "..", ".", "/etc/passwd"] {
            let s = split(&format!("t\n\nATTACHED {B}:\n- ok\n- {name}"));
            assert!(s.bad_attached && s.files.is_empty(), "{name}");
            assert_eq!(s.body, "t");
        }
        for bundle in ["..", "../..", r"..\..", "/tmp", "C:", "short"] {
            let s = split(&format!("t\n\nATTACHED {bundle}:\n- ok"));
            assert!(s.bad_attached && s.bundle.is_none(), "{bundle}");
            assert!(s.files.is_empty(), "{bundle}");
        }
        assert!(!split(&format!("t\n\nATTACHED {B}:\n- ok")).bad_attached);
    }

    #[test]
    fn a_bundle_header_is_not_a_citation() {
        let text = format!("see {B}");
        assert_eq!(crate::id_tokens(&text), [B]);
        assert!(crate::id_tokens(&format!("t\n\nATTACHED {B}:\n- f")).is_empty());
    }
}
