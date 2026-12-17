//! Cases for bounded cat/sed rewrites, `cd` handling and the repeated-cat notice.

use super::hook_bash::respond;
use super::hook_io::Outcome;
use super::hook_token::respond as token;
use crate::common::json::Json;

fn q(text: &str) -> String {
    Json::Str(text.into()).write()
}

fn bash(command: &str, cwd: &str) -> Outcome {
    let input = format!(
        r#"{{"tool_name":"Bash","cwd":{},"tool_input":{{"command":{}}}}}"#,
        q(cwd),
        q(command)
    );

    respond(&input, true)
}

/// The rewritten command of an `allow` outcome.
fn command(out: &Outcome) -> String {
    assert_eq!(out.code, 0, "{}", out.err);

    Json::parse(&out.out)
        .unwrap()
        .get("hookSpecificOutput")
        .get("updatedInput")
        .get("command")
        .as_str()
        .unwrap_or_else(|| panic!("no rewrite: {}", out.out))
        .to_string()
}

#[test]
fn multi_file_cat_is_bounded_in_total() {
    assert_eq!(
        command(&bash("cat a.md b.md c.md d.md", "/tmp")),
        "tail -n +1 a.md b.md c.md d.md | head -n 400"
    );
    assert_eq!(
        command(&bash("cat docs/agents/*.md", "/tmp")),
        "tail -n +1 docs/agents/*.md | head -n 400"
    );
    assert_eq!(
        command(&bash("cat -n a.md b.md", "/tmp")),
        "cat -n a.md b.md | head -n 400"
    );
}

#[test]
fn cat_piped_to_head_is_capped() {
    assert_eq!(
        command(&bash("cat a.md | head -50", "/tmp")),
        "head -n 50 a.md"
    );
    assert_eq!(
        command(&bash("cat a.md | head -n 9000", "/tmp")),
        "head -n 400 a.md"
    );
    assert_eq!(
        command(&bash("cat a.md b.md | head -n 20", "/tmp")),
        "tail -n +1 a.md b.md | head -n 20"
    );
    // other pipelines keep the q wrapper
    assert!(command(&bash("cat a.md | sort | head", "/tmp")).contains("q bash -c"));
}

#[test]
fn cd_steps_stay_outside_and_never_deny() {
    for (cmd, want) in [
        (
            "cd docs; cat agents/SHARED.md",
            "cd docs; head -n 400 agents/SHARED.md",
        ),
        (
            "cd docs && cd agents && cat A.md B.md",
            "cd docs && cd agents && tail -n +1 A.md B.md | head -n 400",
        ),
        (
            "cd /tmp ; cat docs/agents/WORKER.md",
            "cd /tmp ; head -n 400 docs/agents/WORKER.md",
        ),
    ] {
        assert_eq!(command(&bash(cmd, "/tmp")), want);
    }

    let grep = command(&bash("cd /tmp; grep foo x", "/tmp"));
    assert!(
        grep.starts_with("cd /tmp; ") && grep.contains("q bash -c"),
        "{grep}"
    );
    // state a wrapper cannot keep still denies
    for cmd in [
        "export A=1; cat a",
        "cd x; export A=1; cat a",
        "tail -f /tmp/x.log",
    ] {
        assert_eq!(bash(cmd, "/tmp").code, 2, "{cmd}");
    }
}

#[test]
fn large_sed_ranges_are_clamped() {
    assert_eq!(
        command(&bash("sed -n '10,$p' f.rs", "/tmp")),
        "sed -n '10,409p' f.rs"
    );
    assert_eq!(
        command(&bash("sed -n 1,900p f.rs", "/tmp")),
        "sed -n '1,400p' f.rs"
    );
    assert_eq!(
        command(&bash("cd src && sed -n '100,2000p' f.rs", "/tmp")),
        "cd src && sed -n '100,499p' f.rs"
    );
    assert!(command(&bash("sed -n 80,140p f.rs", "/tmp")).contains("q bash -c"));
}

fn token_call(session: &str, cmd: &str, dir: &std::path::Path) -> Outcome {
    let input = format!(
        r#"{{"session_id":{},"tool_name":"Bash","cwd":{},"tool_input":{{"command":{}}}}}"#,
        q(session),
        q(&dir.to_string_lossy()),
        q(cmd)
    );

    token(&input, dir)
}

#[test]
fn repeated_bash_cat_becomes_notice_then_passes() {
    let dir = std::env::temp_dir().join(format!("stilra-recat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "alpha\n".repeat(2500)).unwrap();
    std::fs::write(dir.join("b.txt"), "beta\n").unwrap();

    let first = token_call("s-recat", "cat a.txt b.txt", &dir);
    assert_eq!((first.code, first.out.as_str()), (0, ""));

    let second = command(&token_call("s-recat", "cat a.txt b.txt", &dir));
    assert!(
        second.starts_with("echo '[hook] a.txt b.txt unchanged since"),
        "{second}"
    );

    let third = token_call("s-recat", "cat a.txt b.txt", &dir);
    assert_eq!(third.out, "", "identical repeat passes");

    // a prefix cd is kept, a different file set and a changed file are not deduped
    assert!(
        token_call("s-recat", "cat a.txt", &dir)
            .out
            .contains("unchanged since")
    );
    assert_eq!(token_call("s-other", "cat a.txt", &dir).out, "");
    std::fs::write(dir.join("a.txt"), "changed\n".repeat(3000)).unwrap();
    assert_eq!(token_call("s-recat2", "cat b.txt | head -5", &dir).out, "");
    assert_eq!(token_call("s-recat", "cat a.txt b.txt", &dir).out, "");

    std::fs::remove_dir_all(&dir).unwrap();
}
