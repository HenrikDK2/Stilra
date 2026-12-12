//! The launcher `scripts/hooks/run.sh`: runs the built tool; without it, still enforces the git
//! push guard and passes every other hook with a visible warning.

mod support;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use support::{Repo, Run, bash_event};

/// A scratch checkout root holding a copy of the launcher, with or without the built tool.
fn root(repo: &Repo, with_tool: bool) -> PathBuf {
    let root = repo.dir.parent().unwrap().join("launcher-root");
    let hooks = root.join("scripts/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/hooks/run.sh");
    std::fs::copy(source, hooks.join("run.sh")).unwrap();

    if with_tool {
        let bin = root.join(".target/debug");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::copy(env!("CARGO_BIN_EXE_stilra-dev"), bin.join("stilra-dev")).unwrap();
    }

    root
}

fn launch(root: &Path, repo: &Repo, name: &str, command: &str) -> Run {
    let mut child = Command::new("sh")
        .arg(root.join("scripts/hooks/run.sh"))
        .arg(name)
        .current_dir(&repo.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let event = bash_event(command, &repo.dir);
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();

    Run {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

const PLANTED: [(&str, &str, &str); 4] = [
    (
        "integration-push-guard",
        "git push origin HEAD:main",
        "only the lead pushes to `main`",
    ),
    (
        "integration-push-guard",
        "git push --force origin refactor",
        "only the lead pushes to `refactor`",
    ),
    ("token-guard", "sleep 30", "sleep over 5 s"),
    ("token-guard", "cargo test", "without --quiet"),
];

#[test]
fn launcher_with_the_built_tool_blocks_every_planted_violation() {
    let repo = Repo::new("worker/x", "w");
    let root = root(&repo, true);

    for (name, command, needle) in PLANTED {
        let run = launch(&root, &repo, name, command);
        assert_eq!(
            run.code, 2,
            "{name} {command}: {} {}",
            run.stdout, run.stderr
        );
        assert!(
            run.stderr.contains(needle),
            "{name} {command}: {}",
            run.stderr
        );
    }

    assert_eq!(
        launch(
            &root,
            &repo,
            "integration-push-guard",
            "git push origin HEAD"
        )
        .code,
        0
    );
    let scripted = launch(
        &root,
        &repo,
        "no-heredoc-patch",
        "cat <<EOF > src.rs\nx\nEOF",
    );
    support::assert_allowed(&scripted, "legacy hook allows scripted edits");
}

#[test]
fn launcher_without_the_tool_still_enforces_the_push_guard() {
    let repo = Repo::new("worker/x", "w");
    let root = root(&repo, false);

    for (name, command, needle) in &PLANTED[..2] {
        let run = launch(&root, &repo, name, command);
        assert_eq!(run.code, 2, "{command}: {} {}", run.stdout, run.stderr);
        assert!(run.stderr.contains(needle), "{command}: {}", run.stderr);
    }

    for command in [
        "git push origin main",
        "git push origin +refs/heads/refactor",
        "ls\ngit push origin refactor",
        "cd x && git push -f origin main",
    ] {
        assert_eq!(
            launch(&root, &repo, "integration-push-guard", command).code,
            2,
            "{command}"
        );
    }

    for command in [
        "git push origin HEAD",
        "git push origin worker/mainline",
        "git push origin main-branch",
        "git log main",
    ] {
        assert_eq!(
            launch(&root, &repo, "integration-push-guard", command).code,
            0,
            "{command}"
        );
    }
}

#[test]
fn launcher_without_the_tool_lets_the_lead_push_and_warns_for_other_hooks() {
    let lead = Repo::new("main", "l");
    let root = root(&lead, false);
    assert_eq!(
        launch(
            &root,
            &lead,
            "integration-push-guard",
            "git push origin main"
        )
        .code,
        0
    );

    let repo = Repo::new("worker/x", "w");
    let root = self::root(&repo, false);

    for name in [
        "token-guard",
        "no-heredoc-patch",
        "message-size-guard",
        "result-digest",
    ] {
        let run = launch(&root, &repo, name, "sleep 30");
        assert_eq!(run.code, 0, "{name}");
        assert!(
            run.stderr.contains("not enforced"),
            "{name}: warning on stderr: {}",
            run.stderr
        );
        assert!(
            run.stdout.contains("systemMessage"),
            "{name}: visible warning: {}",
            run.stdout
        );
    }

    let compact = launch(&root, &repo, "compact-focus", "x");
    assert!(
        compact.stdout.is_empty(),
        "plain-text hooks print nothing on stdout: {}",
        compact.stdout
    );
}
