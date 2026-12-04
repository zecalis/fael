//! Text helpers (vendored from fael-core for crate-cut): levenshtein + sibling suggest.

use std::path::Path;

pub fn levenshtein(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + usize::from(ca != *cb))
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

pub fn sibling_suggest(root: &Path, bad: &str) -> Option<String> {
    let dir = bad.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let sib = if dir.is_empty() {
        root.to_path_buf()
    } else {
        root.join(dir)
    };
    let Ok(rd) = std::fs::read_dir(&sib) else {
        return None;
    };
    let mut best: Option<(usize, String)> = None;
    for e in rd.flatten().take(500) {
        let n = e.file_name().to_string_lossy().replace('\\', "/");
        let cand = if dir.is_empty() {
            n
        } else {
            format!("{dir}/{n}")
        };
        if cand == bad {
            continue;
        }
        let d = levenshtein(bad, &cand);
        if best.as_ref().is_none_or(|(bd, _)| d < *bd) {
            best = Some((d, cand));
        }
    }
    let (d, cand) = best?;
    (d <= 2 && d < bad.chars().count()).then_some(cand)
}
