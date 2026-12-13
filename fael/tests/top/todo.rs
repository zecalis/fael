//! `todo` is open work like `issue`: `next` picks it, urgent applies, a changed
//! file never makes it dormant, and closing it owes no fix evidence.

use std::path::Path;
use std::process::Command;

fn fael(dir: &Path, args: &[&str]) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_fael"))
        .args(args)
        .current_dir(dir)
        .env("FAEL_STATE_DIR", dir.join("state"))
        .output()
        .unwrap();
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (o.status.success(), s(&o.stdout), s(&o.stderr))
}

#[test]
fn a_todo_is_open_work_like_an_issue() {
    let d = std::env::temp_dir().join(format!("fael-todo-{}", fael_core::ulid()));
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(d.join("src/a.rs"), "//\n").unwrap();
    for args in [
        &["init", "-q", "-b", "feat/one"][..],
        &["config", "user.name", "Test User"],
        &["config", "user.email", "t@example.com"],
        &["add", "-A"],
        &["commit", "-q", "-m", "init"],
    ] {
        let status = Command::new("git").args(args).current_dir(&d).status();
        assert!(status.unwrap().success());
    }
    let add = |kind: &str, text: &str, extra: &[&str]| {
        let args = ["add", kind, text, "--files", "src/a.rs", "--force"];
        let (ok, out, err) = fael(&d, &[&args[..], extra].concat());
        assert!(ok, "{err}");
        out.split_whitespace().next().unwrap().to_string()
    };
    add("decision", "keep retries", &["--key", "a:b"]);
    let todo = add("todo", "measure retry cost", &["--urgent"]);
    // the file changes: a decision goes dormant, a todo never does
    std::fs::write(d.join("src/a.rs"), "// changed\n").unwrap();
    let (_, out, _) = fael(&d, &["find"]);
    assert!(out.contains("measure retry cost"), "{out}");
    assert!(!out.contains("keep retries"), "{out}");
    let (ok, out, err) = fael(&d, &["next"]);
    assert!(ok && out.contains("measure retry cost"), "{out}{err}");
    let (ok, _, err) = fael(&d, &["close", &todo, "measured"]);
    assert!(ok, "{err}");
}
