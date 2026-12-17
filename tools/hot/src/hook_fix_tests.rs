//! Cases for the denial-replacing rewrites (`hook_fix`) through the Bash hook.

use super::hook_bash::respond;
use super::hook_bash_tests::RAW_BLOCKED;

fn run(command: &str, extra: &str) -> super::hook_io::Outcome {
    let cmd = crate::common::json::Json::Str(command.into()).write();
    let cwd = crate::common::json::Json::Str(std::env::temp_dir().to_string_lossy().into()).write();

    respond(
        &format!(r#"{{"tool_name":"Bash","cwd":{cwd},"tool_input":{{"command":{cmd}{extra}}}}}"#),
        true,
    )
}

#[test]
fn raw_reads_are_rewritten_not_denied() {
    for cmd in RAW_BLOCKED {
        for extra in ["", r#","run_in_background":true"#] {
            let out = run(cmd, extra);
            assert_eq!(out.code, 0, "{cmd}");
            assert!(
                out.out.contains("tools/scripts/dev/q")
                    || out.out.contains("head -n")
                    || out.out.contains("sed -n '"),
                "{cmd}: {}",
                out.out
            );
            assert!(out.out.contains(r#""permissionDecision":"allow""#), "{cmd}");
        }
    }

    let cd = run("cd /tmp && grep -rn foo src", "");
    assert!(cd.out.contains("cd /tmp && "), "{}", cd.out);
    assert!(cd.out.contains("q bash -c"), "{}", cd.out);

    let semi = run("cd /tmp; grep foo x", "");
    assert!(semi.out.contains("cd /tmp; "), "{}", semi.out);

    for cmd in ["tail -f /tmp/x.log", "export A=1; grep a b"] {
        assert_eq!(run(cmd, "").code, 2, "{cmd}");
    }

    assert_eq!(run("sleep 30", "").code, 2);
    assert_eq!(run("cargo build; grep a b", "").code, 2);
    assert_eq!(run("grep a b", "").err, "");
}

#[test]
fn big_cat_becomes_bounded_head() {
    let dir = std::env::temp_dir().join(format!("stilra-bash-fix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let big = dir.join("big.txt");
    std::fs::write(&big, "x\n".repeat(450)).unwrap();

    for cmd in [
        format!("cat {}", big.display()),
        format!("sed -n p {}", big.display()),
    ] {
        let out = run(&cmd, "");
        assert_eq!(out.code, 0, "{cmd}");
        assert!(
            out.out
                .contains(&format!(r#""command":"head -n 400 {}""#, big.display())),
            "{}",
            out.out
        );
        assert!(out.out.contains("450 lines"), "{}", out.out);
    }

    std::fs::remove_dir_all(&dir).unwrap();
}
