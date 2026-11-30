//! A scope directory that holds many files (issue 01M8JZ3M3): scopes overlap by prefix, so
//! it overlaps every chunk or issue naming any file under it, and unrelated work gets
//! ordered `--after` this chunk. Said at `add|edit` with the count; never refused — the
//! chunk may really need the whole directory.

use std::path::Path;

/// More tracked files than this under one scope directory is said.
const MANY: usize = 20;

/// The warning for scope path `p` of chunk `uid`; `None` for a file, a small directory,
/// or a path git cannot list.
pub(crate) fn warning(root: &Path, uid: &str, p: &str) -> Option<String> {
    let dir = p.trim_end_matches('/');
    if dir.is_empty() || !root.join(dir).is_dir() {
        return None;
    }
    let n = crate::git(root, &["ls-files", "--", dir])?.lines().count();
    (n > MANY).then(|| {
        format!(
            "warning: scope {p:?} is a directory of {n} files — work on any of them overlaps this chunk and may be ordered --after it; know the files? fael chunk edit {uid} --scope <files>"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{MANY, warning};
    use std::process::Command;

    #[test]
    fn only_a_directory_over_the_limit_is_said() {
        let d = std::env::temp_dir().join(format!("fael-broad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (dir, n) in [("big", MANY + 1), ("small", MANY)] {
            std::fs::create_dir_all(d.join(dir)).unwrap();
            for i in 0..n {
                std::fs::write(d.join(dir).join(format!("{i}.rs")), "x").unwrap();
            }
        }
        for args in [&["init", "-q"][..], &["add", "."]] {
            let ok = Command::new("git").args(args).current_dir(&d).status();
            assert!(ok.unwrap().success(), "git {args:?}");
        }
        let w = warning(&d, "C1", "big/").expect("over the limit");
        assert!(
            w.contains("21 files") && w.contains("fael chunk edit C1"),
            "{w}"
        );
        assert_eq!(warning(&d, "C1", "small"), None);
        assert_eq!(warning(&d, "C1", "big/0.rs"), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
