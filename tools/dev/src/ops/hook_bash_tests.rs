//! Cases for the Bash PreToolUse hook (port of the former bash_guard_test.py).

use super::hook_bash::{
    DEV_MSG, HEAVY_MSG, JOBS_MSG, READ_MSG, SLEEP_MSG, respond, rewrite, verdict, whole_read,
};
use super::hook_raw::RAW_MSG;
use std::path::Path;

const BLOCKED: &[&str] = &[
    "cargo build",
    "cargo test --workspace",
    "cargo clippy --all-targets",
    "cargo test -p stilra-wm",
    "cargo check -p stilra-bench",
    "cargo build -p stilra-config --release",
    "cargo build --timings -p stilra-config",
    "cargo build --profile fast",
    "just stress",
    "just bench-wm",
    "just session",
    "nix build .#x",
    "nix flake check",
    "tools/scripts/dev/dev cargo build",
    "tools/scripts/dev/dev just stress",
    "cd x && cargo test",
    "echo hi; cargo check",
];
const JOBS: &[&str] = &[
    "CARGO_BUILD_JOBS=2 tools/scripts/dev/dev cargo nextest run",
    "cd x && CARGO_BUILD_JOBS=1 cargo check",
    "export CARGO_BUILD_JOBS=4",
    "cargo build -j 2",
    "cargo build -j2",
    "cargo test --jobs 2 -p stilra-config",
    "cargo test --jobs=2 -p stilra-config",
    "just -j 2 check",
    "tools/scripts/dev/dev cargo build -j 2",
    "NEXTEST_TEST_THREADS=2 cargo nextest run",
    "RUST_TEST_THREADS=1 tools/scripts/dev/dev just test",
    "CARGO_BUILD_JOBS=$(nproc) cargo check -p stilra-config",
];
const JOBS_ALLOWED: &[&str] = &[
    "make -j",
    "make -j 8",
    "nix build -j 4 .#x",
    "journalctl -j",
    "tools/scripts/dev/dev nix build -j 4",
    "cargo build -j $(nproc)",
    "NEXTEST_TEST_THREADS=$(nproc) cargo nextest run",
    "RUST_TEST_THREADS=abc cargo test -p stilra-config",
    "cargo nextest run -p stilra-config",
];
const ALLOWED: &[&str] = &[
    "cargo test -p stilra-config foo",
    "cargo check -p stilra-config",
    "tools/scripts/dev/dev cargo check -p stilra-config",
    "cd x && cargo test -p stilra-config",
    "just check-docs",
    "cargo fmt",
    "sleep 5",
    "ls && sleep 10",
    "just wait",
    "just wait --max-minutes 10 --until-file /tmp/done",
    "tools/scripts/dev/stilra-dev wait --max-minutes 5",
];
const SLEEPS: &[&str] = &[
    "sleep 30",
    "sleep 1m",
    "cd x && sleep 11",
    "while true; do ls; sleep 2; done",
];
pub const RAW_BLOCKED: &[&str] = &[
    "grep -n \"x\" -r dir | head -3; sed -n 80,140p file.rs",
    "grep -rn foo src | head",
    "rg foo src",
    "find . -name '*.rs'",
    "cat a.rs",
    "cat a.rs b.rs | head -20",
    "head -20 a.rs",
    "tail -n 30 a.rs",
    "sed -n 80,140p file.rs",
    "sed -n '5p' file.rs",
    "sed -n '10,$p' file.rs",
    "awk '/x/ {print $1}' a.rs",
    "ls -R src",
    "ls -laR src",
    "cd x && grep foo a.rs",
    "echo hi || cat a.rs",
    "echo hi\ncat a.rs",
    "FOO=1 grep foo a.rs",
    "for f in a b; do grep foo $f; done",
    "(cat a.rs)",
    "tools/scripts/dev/dev grep foo a.rs",
];
const RAW_ALLOWED: &[&str] = &[
    "git log --oneline | head -5",
    "git diff | grep foo",
    "tools/scripts/dev/dev cargo check -p x 2>&1 | grep error",
    "cargo fmt 2>&1 | tail -5",
    "ls | head",
    "ls src",
    "sed -i 's/a/b/' file.rs",
    "sed -i -n 's/a/b/p' file.rs",
    "sed -n 's/a/b/p'",
    "cat > f.txt <<'EOF'\ngrep foo\ncat x\nEOF",
    "cat <<EOF > f.txt\nhead x\nEOF",
    "python3 -c \"print(1)\ncat\"",
    "python3 edit.py",
    "tools/scripts/dev/q grep -rn foo src",
    "tools/scripts/dev/q bash -c 'grep foo a.rs; cat b.rs | head'",
    "tools/scripts/dev/q -s find . -name x",
    "echo 'a; grep b'",
];

fn v(command: &str, background: bool) -> Option<String> {
    verdict(command, background, Path::new("/"), true)
}

fn expect(command: &str, background: bool, want: Option<&str>) {
    assert_eq!(v(command, background).as_deref(), want, "{command}");
}

#[test]
fn heavy_commands_block_in_the_foreground_only() {
    for cmd in BLOCKED {
        assert!(v(cmd, false).unwrap().ends_with(HEAVY_MSG), "{cmd}");
        expect(cmd, true, None);
    }

    let msg = v("echo hi; cargo check", false).unwrap();
    assert!(msg.contains("`cargo check`") && msg.contains("nothing in this command ran"));
    expect("cargo build", false, Some(HEAVY_MSG));
    assert_eq!(
        verdict("cargo build", false, Path::new("/"), false).as_deref(),
        Some(DEV_MSG)
    );
}

#[test]
fn allowed_and_job_limits() {
    for cmd in ALLOWED.iter().chain(JOBS_ALLOWED) {
        expect(cmd, true, None);
    }

    for cmd in ALLOWED {
        expect(cmd, false, None);
    }

    for cmd in JOBS {
        expect(cmd, false, Some(JOBS_MSG));
        expect(cmd, true, Some(JOBS_MSG));
    }
}

#[test]
fn sleep_polling() {
    for cmd in SLEEPS {
        expect(cmd, false, Some(SLEEP_MSG));
    }

    expect("sleep 30", true, None);
    expect("while true; do sleep 2; done", true, None);
    let until = "until test -f /tmp/done; do sleep 120; done; echo finished";
    expect(until, false, Some(SLEEP_MSG));
    expect(until, true, None);
}

#[test]
fn raw_reads() {
    for cmd in RAW_BLOCKED {
        expect(cmd, false, Some(RAW_MSG));
        expect(cmd, true, Some(RAW_MSG));
    }

    for cmd in RAW_ALLOWED {
        expect(cmd, false, None);
    }

    for cmd in [
        "head -n 20 /tmp/q-abc123.log",
        "tail -n 5 /tmp/q-abc123.log",
        "tail -20 /tmp/q-x1.log",
    ] {
        expect(cmd, false, None);
    }

    for cmd in [
        "head -n 20 /tmp/other.log",
        "tail -n 5 a.rs /tmp/q-x1.log",
        "tail -f /tmp/q-x1.log",
    ] {
        expect(cmd, false, Some(RAW_MSG));
    }
}

#[test]
fn main_forms() {
    let lp = "until test -f /tmp/done; do sleep 120; done; echo finished";
    let doc = |tool: &str, extra: &str| {
        format!(r#"{{"tool_name":"{tool}","tool_input":{{"command":"{lp}"{extra}}}}}"#)
    };
    let fg = respond(&doc("Bash", ""), true);
    assert_eq!((fg.code, fg.err.as_str()), (2, SLEEP_MSG));
    assert_eq!(
        respond(&doc("Bash", r#","run_in_background":true"#), true),
        Default::default()
    );
    assert_eq!(respond(&doc("Monitor", ""), true), Default::default());
    assert_eq!(respond("not json", true), Default::default());
}

#[test]
fn rewrites_allow_with_context() {
    let out = respond(
        r#"{"tool_name":"Bash","tool_input":{"command":"git fetch origin"}}"#,
        true,
    );
    assert_eq!(out.code, 0);
    assert!(
        out.out.contains(r#""permissionDecision":"allow""#),
        "{}",
        out.out
    );
    assert!(out.out.contains("additionalContext"), "{}", out.out);
    assert!(
        out.out
            .contains(r#""updatedInput":{"command":"git fetch -q origin"}"#),
        "{}",
        out.out
    );
}

#[test]
fn whole_file_reads_and_git_rewrites() {
    let dir = std::env::temp_dir().join(format!("stilra-bash-hook-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("big.txt"), "x\n".repeat(450)).unwrap();
    std::fs::write(dir.join("small.txt"), "x\n".repeat(20)).unwrap();

    for cmd in [
        "cat big.txt",
        "sed -n p big.txt",
        "sed -n '1,$p' big.txt",
        "cat small.txt",
        "sed -n '5,20p' big.txt",
        "cat big.txt | head -5",
    ] {
        assert_eq!(
            verdict(cmd, false, &dir, true).as_deref(),
            Some(RAW_MSG),
            "{cmd}"
        );
    }

    assert!(whole_read("cat big.txt", &dir));
    assert!(whole_read("sed -n '1,$p' big.txt", &dir));
    assert!(!whole_read("cat small.txt", &dir));
    assert!(!whole_read("sed -n '5,20p' big.txt", &dir));
    assert!(READ_MSG.contains("400"));
    std::fs::write(dir.join("a.txt"), "").unwrap();

    let git = |cmd: &str| rewrite(cmd, &dir, false);
    assert_eq!(
        git("git fetch origin dev").as_deref(),
        Some("git fetch -q origin dev")
    );
    assert_eq!(git("git fetch -q origin"), None);
    let show = git("git show HEAD").unwrap();
    assert!(
        show.contains("git show --stat HEAD; git show HEAD | head -200"),
        "{show}"
    );
    assert!(
        git("git diff origin/dev")
            .unwrap()
            .contains("git diff --stat")
    );

    for cmd in [
        "git diff --full HEAD",
        "git show HEAD:a.txt",
        "git diff HEAD -- a",
        "git diff a.txt",
        "git diff HEAD | wc -l",
    ] {
        assert_eq!(git(cmd), None, "{cmd}");
    }

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn q_wrap() {
    let out = rewrite("grep -rn foo src", Path::new("/"), false).unwrap();
    assert!(out.contains("/tools/scripts/dev/q bash -c "), "{out}");
    assert_eq!(rewrite("grep foo | head", Path::new("/"), false), None);
    assert_eq!(rewrite("grep -rn foo src", Path::new("/"), true), None);
    assert_eq!(rewrite("ls", Path::new("/"), false), None);
}
