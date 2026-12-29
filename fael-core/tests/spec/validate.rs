use crate::common::*;
use fael_core::*;
use std::path::PathBuf;

#[test]
fn empty_files_rejected() {
    let e = validate(&row("note", &[]), &Config::default()).unwrap_err();
    assert_eq!(
        e,
        "rejected: files is required — name the file(s) this is about"
    );
    assert!(validate(&row("note", &["  "]), &Config::default()).is_err());
}

#[test]
fn undeclared_kind_rejected_with_allowed_list() {
    let e = validate(&row("bug", &["a.rs"]), &Config::default()).unwrap_err();
    assert!(
        e.starts_with("rejected: kind must be one of decision|issue|todo|note (+ config.kinds)"),
        "{e}"
    );
    let cfg = Config {
        kinds: vec!["bug".into()],
        ..Config::default()
    };
    assert!(validate(&row("bug", &["a.rs"]), &cfg).is_ok());
}

#[test]
fn key_rules() {
    for bad in [
        "Auth:Session",
        "auth::x",
        ":auth",
        "auth:",
        "a b",
        &"a".repeat(65),
    ] {
        assert!(valid_key(bad).is_err(), "{bad} should be rejected");
    }
    for good in [
        "auth",
        "auth:session:timeout",
        "v0.1_x-y:z",
        &"a".repeat(64),
    ] {
        assert!(valid_key(good).is_ok(), "{good} should pass");
    }
    let mut r = row("note", &["a.rs"]);
    r.key = Some("Auth:Session".into());
    assert!(validate(&r, &Config::default()).is_err());
}

#[test]
fn size_and_secret_rejected() {
    let mut r = row("note", &["a.rs"]);
    r.text = "ก".repeat(3500); // 10.5 KB of Thai
    assert!(
        validate(&r, &Config::default())
            .unwrap_err()
            .contains("limit is 10240")
    );
    r.text = "token ghp_abcdefghijklmnopqrstuvwxyz0123 leaked".into();
    assert!(
        validate(&r, &Config::default())
            .unwrap_err()
            .contains("secret")
    );
    r.text = "AKIA is the prefix AWS keys use".into(); // prose about a prefix is fine
    assert!(validate(&r, &Config::default()).is_ok());
}

/// A hand-off is one row per topic, so it gets its own cap — and `row_bytes`,
/// set for the rows that are pushed again and again, does not lower it.
#[test]
fn a_handoff_has_its_own_size_cap() {
    let cfg = Config {
        row_bytes: 2048,
        ..Config::default()
    };
    let mut r = row("todo", &["a.rs"]);
    r.key = Some("billing:handoff".into());
    r.text = "ก".repeat(20_000); // 60 KB of Thai
    assert!(validate(&r, &cfg).is_ok());
    r.text = "ก".repeat(22_000); // 66 KB
    let e = validate(&r, &cfg).unwrap_err();
    assert!(
        e.contains("limit is 65536") && e.contains("--attach"),
        "{e}"
    );
    r.key = Some("billing:rules".into());
    r.text = "ก".repeat(1000);
    let e = validate(&r, &cfg).unwrap_err();
    assert!(e.contains("limit is 2048") && e.contains("split"), "{e}");
}

#[test]
fn urgent_is_for_issues() {
    let mut r = row("issue", &["a.rs"]);
    r.urgent = Some(1.0);
    assert!(validate(&r, &Config::default()).is_ok());
    r.kind = "decision".into();
    assert!(
        validate(&r, &Config::default())
            .unwrap_err()
            .contains("urgent is for issues")
    );
    r.kind = "note".into();
    assert!(validate(&r, &Config::default()).is_err());
}

#[test]
fn files_normalised_to_repo_relative() {
    let (root, cwd) = (PathBuf::from("/r/repo"), PathBuf::from("/r/repo/src"));
    let n = |f: &str| normalize_files(&[f.to_string()], &cwd, &root);
    assert_eq!(n("auth.rs").unwrap(), ["src/auth.rs"]); // relative = from cwd
    assert_eq!(n("./auth.rs").unwrap(), ["src/auth.rs"]);
    assert_eq!(n("../docs//a.md").unwrap(), ["docs/a.md"]);
    assert_eq!(n("/r/repo/src/x.rs").unwrap(), ["src/x.rs"]); // hooks send absolute paths
    assert_eq!(n("sub\\win.rs").unwrap(), ["src/sub/win.rs"]);
    assert_eq!(n(" doc:pricing ").unwrap(), ["doc:pricing"]);
    assert_eq!(n("issue:#12").unwrap(), ["issue:#12"]);
    assert_eq!(n("doc:pricing/2026").unwrap(), ["doc:pricing/2026"]); // ref is opaque
    assert!(n("doc:").unwrap_err().contains("no ref"));
    for bad in [
        "../../etc/passwd",
        "/etc/passwd",
        "/r/repo2/a.rs",
        "..",
        "/r/repo",
    ] {
        assert!(n(bad).unwrap_err().contains("outside the repo"), "{bad}");
    }
    let win = normalize_files(
        &["C:\\w\\repo\\a.rs".into()],
        &PathBuf::from("C:\\w\\repo"),
        &PathBuf::from("C:\\w\\repo"),
    );
    assert_eq!(win.unwrap(), ["a.rs"]);
}

#[test]
fn validate_rejects_non_canonical_files() {
    for bad in [
        "./a.rs",
        "../a.rs",
        "/abs/a.rs",
        "C:/a.rs",
        "a\\b.rs",
        "a//b.rs",
        "a/./b.rs",
        "a/",
        "doc:",
        "doc: ",
    ] {
        let e = validate(&row("note", &[bad]), &Config::default()).unwrap_err();
        assert!(e.contains("not repo-relative"), "{bad}: {e}");
    }
    for ok in [
        "a.rs",
        "src/a.rs",
        ".github/ci.yml",
        "doc:pricing",
        "issue:#12",
    ] {
        assert!(
            validate(&row("note", &[ok]), &Config::default()).is_ok(),
            "{ok}"
        );
    }
}

/// A bump event (format.md §Bump) is a carrier naming the row it moves: no
/// kind, no files, a `bumps` id; anything else is rejected before writing.
#[test]
fn bump_event_is_a_carrier_naming_its_row() {
    let cfg = Config::default();
    let ev = Row::bumped("tester-0000", "01J8ZQ3K4M7N2P5R8T1V4X6Y9A");
    assert!(validate_bump(&ev, &cfg).is_ok());
    assert_eq!(ev.text, "01J8ZQ3K4M7N2P5R8T1V4X6Y9A bumped");
    let mut kinded = ev.clone();
    kinded.kind = "note".into();
    assert!(
        validate_bump(&kinded, &cfg)
            .unwrap_err()
            .contains("no kind")
    );
    let mut blank = ev.clone();
    blank.bumps = Some(" ".into());
    assert!(
        validate_bump(&blank, &cfg)
            .unwrap_err()
            .contains("id of the row")
    );
    // an add row's validate never lets an event through as a result
    assert!(validate(&ev, &cfg).is_err());
}
