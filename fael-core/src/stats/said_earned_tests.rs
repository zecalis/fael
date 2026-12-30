//! Each say kind earns on its own outcome.

use super::*;
use std::path::{Path, PathBuf};

pub(in crate::stats) fn rows(jsonl: &str) -> Vec<crate::Row> {
    let (mut out, mut w) = (vec![], vec![]);
    crate::log::parse(jsonl.as_bytes(), "t.jsonl", &mut out, &mut w);
    out
}

#[test]
fn each_kind_earns_on_its_own_outcome() {
    let row = |id: &str, kind: &str, extra: &str| {
        format!(
            "{{\"v\":1,\"id\":\"{id}\",\"ts\":\"2026-09-26T00:00:00Z\",\"by\":\"w\",\"kind\":\"{kind}\",\"text\":\"t\",\"files\":[\"a.rs\"]{extra}}}\n"
        )
    };
    // N is a note; F is filed by session s1 after the notice; A is closed
    // and G is closed too, the latter earning only the cited line
    let log = Log {
        rows: rows(
            &(row("D", "decision", "")
                + &row("N", "note", "")
                + &row("A", "issue", "")
                + &row("G", "issue", "")
                + &row("U", "decision", "")
                + "{\"v\":1,\"id\":\"F\",\"ts\":\"2026-09-26T00:09:00Z\",\"by\":\"w\",\"kind\":\"issue\",\"text\":\"t\",\"files\":[\"a.rs\"],\"session\":\"s1\"}\n"),
        ),
        closes: rows(
            "{\"v\":1,\"id\":\"C\",\"ts\":\"2026-09-26T00:08:00Z\",\"by\":\"w\",\"kind\":\"close\",\"text\":\"t\",\"files\":[],\"ref\":\"A\"}\n{\"v\":1,\"id\":\"C2\",\"ts\":\"2026-09-26T00:09:30Z\",\"by\":\"w\",\"kind\":\"close\",\"text\":\"t\",\"files\":[],\"ref\":\"G\"}\n",
        ),
        ..Log::default()
    };
    let line = |min: u8, rest: &str| {
        format!(
            "{{\"ts\":\"2026-09-26T00:0{min}:00.000Z\",\"repo\":\"/w/r\",\"client\":\"claude\",\"session\":\"/t/s1.jsonl\",{rest}}}\n"
        )
    };
    // a pull knows only $CLAUDE_CODE_SESSION_ID, the hook's transcript stem
    let pull = |min: u8, rest: &str| {
        format!(
            "{{\"ts\":\"2026-09-26T00:0{min}:00.000Z\",\"repo\":\"/w/r\",\"client\":\"claude\",\"session\":\"s1\",\"event\":\"find\",{rest}}}\n"
        )
    };
    // a brief names no key: its rows are the line's ids
    let usage = line(
        0,
        r#""event":"session-start","ids":["D","U"],"said":[{"kind":"brief"}]"#,
    ) + &line(
        1,
        r#""event":"edit","ids":["D","N","U"],"said":[{"kind":"row","key":"D"},{"kind":"row","key":"N"},{"kind":"row","key":"U"},{"kind":"bodies"},{"kind":"ask","key":"A"},{"kind":"ask","key":"*"},{"kind":"cited","key":"G"},{"kind":"finding","key":"a.rs"},{"kind":"finding","key":"z.rs"},{"kind":"notice"},{"kind":"fixed"},{"kind":"fixcommit"}]"#,
    ) + &line(
        2,
        r#""event":"prompt","ids":[],"said":[{"kind":"pointer","key":"k:x"},{"kind":"pointer","key":"k:y"}]"#,
    ) + &line(
        3,
        r#""event":"in-context","ids":[],"in_context":["D"],"in_context_notes":["N"]"#,
    ) + &pull(4, r#""found":["D"],"q":{"key":"k:x"}"#)
        + &pull(5, r#""found":["D"],"q":{"files":["b.rs"]}"#);
    // D was opened before the compact, O after it, A closed after it, N never
    let usage = usage
        + &pull(5, r#""found":["D"],"q":{"id":"D"}"#)
        + &line(
            6,
            r#""event":"session-start","ids":[],"said":[{"kind":"carried","key":"D"},{"kind":"carried","key":"O"},{"kind":"carried","key":"A"},{"kind":"carried","key":"N"}]"#,
        )
        + &pull(7, r#""found":["X","O"],"q":{"id":"X,O"}"#);
    let p = super::super::parse::parse(
        &usage,
        Path::new("/w/state/usage.jsonl"),
        &[PathBuf::from("/tmp")],
    );
    let y = yields(&p, &HashMap::from([("/w/r".to_string(), log)]));
    let got = |k: &str| (y[k].said, y[k].earned);
    assert_eq!(got("row"), (2, 1), "D in context, U never");
    assert_eq!(got("note"), (1, 1));
    assert_eq!(got("ask"), (1, 1), "A closed, * not counted");
    assert_eq!(got("pointer"), (2, 1), "k:x pulled, k:y never");
    assert_eq!(got("bodies"), (1, 1), "a find by id after it");
    assert_eq!(got("carried"), (4, 2), "O opened and A closed after it");
    assert_eq!(got("cited"), (1, 1), "G closed after the commit line");
    assert_eq!(
        got("finding"),
        (2, 1),
        "F filed on a.rs by s1, none on z.rs"
    );
    assert_eq!(got("notice"), (1, 1), "F filed by s1 after it");
    assert_eq!([got("fixed"), got("fixcommit")], [(1, 1); 2], "F after");
    assert_eq!(got("brief"), (2, 1), "D in context, U never");
    // a pull's outcome line is no injection
    assert_eq!(p.n, 4, "two session-starts + edit + prompt");
}
