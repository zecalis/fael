//! `fael sweep --input` through the real binary: a `to=owner` issue is already in a lane, so it
//! sits in `owner` and joins no group, and the hint fields are there even when empty.

use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

fn fael(dir: &Path, args: &[&str]) -> String {
    let o = Command::new(crate::common::fael_bin())
        .args(args)
        .current_dir(dir)
        .env("FAEL_STATE_DIR", dir.join("state"))
        .env_remove("FAEL_DIR")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("FAEL_SESSION")
        .env_remove("CODEX_THREAD_ID")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn an_owner_issue_is_apart_and_empty_hints_are_still_sent() {
    let d = std::env::temp_dir().join(format!("fael-sweep-{}", fael_crew::ids::ulid()));
    std::fs::create_dir_all(&d).unwrap();
    let git = Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&d)
        .status()
        .unwrap();
    assert!(git.success());
    let add = |title: &str, to: &[&str]| {
        let mut a = vec!["add", "issue", title, "--files", "a.rs"];
        a.extend(to);
        let out = fael(&d, &a);
        out.split_whitespace().next().unwrap().to_string()
    };
    let agent = add("The count lags one refresh", &[]);
    let owner = add("Pick the release channel", &["--to", "owner"]);

    let v: Value = serde_json::from_str(&fael(&d, &["sweep", "--input"])).unwrap();
    for (list, id) in [("issues", agent), ("owner", owner)] {
        assert_eq!(v[list].as_array().unwrap().len(), 1, "{v}");
        let i = &v[list][0];
        assert_eq!(i["id"], id.as_str(), "{v}");
        assert_eq!(i["fits"], json!([]), "{v}");
        assert_eq!(i["shares"], json!([]), "{v}");
        assert_eq!(i.get("fix_landed"), Some(&Value::Null), "{v}");
    }
}
