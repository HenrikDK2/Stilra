//! Cases for the token-saving hook (port of the former token_guard_test.py).

use super::hook_fix::{fix_grep, fix_read};
use super::hook_token::{check_agent, check_bash, check_read, record_read, respond};
use super::hook_token_state::{State, state_path};
use crate::common::json::Json;
use std::path::PathBuf;

struct Fixture {
    dir: PathBuf,
    big: PathBuf,
    small: PathBuf,
}

fn fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("stilra-token-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let big = dir.join("big.rs");
    let small = dir.join("small.rs");
    std::fs::write(&big, "fn some_function_name() {}\n".repeat(600)).unwrap();
    std::fs::write(&small, "fn x() {}\n").unwrap();

    Fixture { dir, big, small }
}

fn j(text: &str) -> Json {
    Json::parse(text).unwrap()
}

fn quoted(path: &std::path::Path) -> String {
    Json::Str(path.to_string_lossy().into_owned()).write()
}

fn read(case: &Fixture, path: &std::path::Path, extra: &str) -> Json {
    let (cwd, file) = (quoted(&case.dir), quoted(path));

    j(&format!(
        r#"{{"tool_name":"Read","cwd":{cwd},"tool_input":{{"file_path":{file}{extra}}}}}"#
    ))
}

fn as_tool(mut data: Json, tool: &str) -> Json {
    if let Json::Obj(fields) = &mut data {
        fields.retain(|(k, _)| k != "tool_name");
        fields.push(("tool_name".into(), Json::Str(tool.into())));
    }

    data
}

#[test]
fn big_read_is_capped_not_refused() {
    let f = fixture("big");
    let out = fix_read(&read(&f, &f.big, "")).unwrap();
    assert_eq!(out.code, 0);
    assert!(
        out.out.contains(r#""permissionDecision":"allow""#),
        "{}",
        out.out
    );
    assert!(out.out.contains(r#""limit":400"#), "{}", out.out);
    assert!(out.out.contains("just ctx outline"), "{}", out.out);
    assert!(check_read(&read(&f, &f.big, ""), &mut State::default()).is_none());

    for extra in [
        r#","offset":1,"limit":50"#,
        r#","limit":900"#,
        r#","offset":5"#,
    ] {
        assert!(fix_read(&read(&f, &f.big, extra)).is_none(), "{extra}");
    }

    assert!(fix_read(&read(&f, &f.small, "")).is_none());
    let md = f.dir.join("a.md");
    std::fs::write(&md, "text\n".repeat(3000)).unwrap();
    assert!(
        fix_read(&read(&f, &md, ""))
            .unwrap()
            .out
            .contains("just section")
    );
}

#[test]
fn reread_dedupe_and_invalidation() {
    let f = fixture("reread");
    let mut s = State::default();
    let req = read(&f, &f.small, "");
    assert!(check_read(&req, &mut s).is_none());
    record_read(&req, &mut s);
    assert!(check_read(&req, &mut s).unwrap().contains("REREAD"));
    assert!(check_read(&req, &mut s).is_none());
    record_read(&req, &mut s);
    record_read(&as_tool(req.clone(), "Edit"), &mut s);
    assert!(check_read(&req, &mut s).is_none());
    record_read(&req, &mut s);
    std::fs::write(&f.small, "fn x() {}\n// more\n").unwrap();
    assert!(check_read(&req, &mut s).is_none());

    let (mut a, mut b) = (State::default(), State::default());
    std::fs::write(&f.small, "fn x() {}\n").unwrap();
    record_read(&req, &mut a);
    assert!(check_read(&req, &mut a).unwrap().contains("REREAD"));
    assert!(check_read(&req, &mut b).is_none());
}

#[test]
fn instructions_are_always_readable() {
    let f = fixture("instr");
    let docs = f.dir.join("docs/agents");
    std::fs::create_dir_all(&docs).unwrap();
    let mut s = State::default();

    for p in [
        docs.join("WORKER.md"),
        f.dir.join("AGENTS.md"),
        f.dir.join("CLAUDE.md"),
    ] {
        std::fs::write(&p, "rule\n".repeat(3000)).unwrap();
        let req = read(&f, &p, "");

        for _ in 0..3 {
            record_read(&req, &mut s);
            assert!(check_read(&req, &mut s).is_none(), "{}", p.display());
        }
    }
}

#[test]
fn state_is_keyed_per_agent() {
    let root = std::env::temp_dir();
    let base = r#""session_id":"s1","transcript_path":"/t/a.jsonl""#;
    let at = |extra: &str| state_path(&j(&format!("{{{base}{extra}}}")), &root);
    let (main, a1, a2) = (at(""), at(r#","agent_id":"a1""#), at(r#","agent_id":"a2""#));
    assert_eq!(main, at(""));
    assert!(main != a1 && a1 != a2 && main != a2);
    assert!(state_path(&j(r#"{"tool_name":"Read"}"#), &root).is_none());
}

#[test]
fn grep_agent_and_bash() {
    let f = fixture("misc");
    let mut s = State::default();
    let sym = j(r#"{"tool_input":{"pattern":"RenderState","output_mode":"content"}}"#);
    let capped = fix_grep(&sym).unwrap().out;
    assert!(capped.contains(r#""head_limit":40"#), "{capped}");
    assert!(capped.contains("just ctx show RenderState"), "{capped}");

    for ti in [
        r#"{"pattern":"a b","output_mode":"content"}"#,
        r#"{"pattern":"RenderState","output_mode":"content","path":"libs"}"#,
        r#"{"pattern":"RenderStateX","output_mode":"files_with_matches"}"#,
    ] {
        assert!(
            fix_grep(&j(&format!(r#"{{"tool_input":{ti}}}"#))).is_none(),
            "{ti}"
        );
    }

    let broad =
        j(r#"{"tool_input":{"prompt":"Explore the codebase and find all uses of the renderer"}}"#);
    assert!(check_agent(&broad, &mut s).unwrap().contains("BROAD"));
    assert!(check_agent(&broad, &mut s).is_none());
    let pathy = j(r#"{"tool_input":{"prompt":"Explore packages/stilra-wm/main/src/render"}}"#);
    assert!(check_agent(&pathy, &mut s).is_none());

    let bash = |cmd: &str| {
        let cwd = quoted(&f.dir);
        j(&format!(
            r#"{{"cwd":{cwd},"tool_input":{{"command":{}}}}}"#,
            Json::Str(cmd.into()).write()
        ))
    };
    let cat = bash(&format!("cat {}", f.big.display()));
    assert!(check_bash(&cat, &mut s).is_none());

    for cmd in [
        "rg -n foo src",
        "git log -n 5",
        "git log --oneline | head",
        &format!("cat {}", f.small.display()),
    ] {
        assert!(check_bash(&bash(cmd), &mut s).is_none(), "{cmd}");
    }

    assert!(
        check_bash(&bash("git log"), &mut s)
            .unwrap()
            .contains("git log")
    );
}

#[test]
fn hook_round_trip_rewrites_big_read_and_session_start_resets() {
    let f = fixture("rt");
    let doc = |event: &str| {
        let file = quoted(&f.big);

        format!(
            r#"{{"session_id":"rt","hook_event_name":"{event}","tool_name":"Read","tool_input":{{"file_path":{file}}}}}"#
        )
    };

    for event in ["PreToolUse", "PreToolUse", "SessionStart"] {
        let out = respond(&doc(event), &f.dir);
        assert_eq!(out.code, 0);
        assert_eq!(out.out.contains(r#""limit":400"#), event == "PreToolUse");
    }

    let log = r#"{"session_id":"rt","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"git log"}}"#;
    assert_eq!(respond(log, &f.dir).code, 2);
    assert_eq!(respond(log, &f.dir).code, 0);
    assert_eq!(respond("garbage", &f.dir).code, 0);
}
