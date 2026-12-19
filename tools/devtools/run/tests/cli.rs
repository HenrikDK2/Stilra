//! The binary against real processes: exit codes, logs and what each kind of command prints.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

type Outcome = Result<(), Box<dyn std::error::Error>>;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("run-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let status = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()?;
        assert!(status.success());
        Ok(Self(dir))
    }

    fn run(&self, args: &[&str]) -> std::io::Result<(i32, String)> {
        let out = Command::new(env!("CARGO_BIN_EXE_run"))
            .args(args)
            .current_dir(&self.0)
            .output()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        Ok((out.status.code().unwrap_or(-1), text))
    }

    /// A stand-in program that prints `output` and exits with `code`.
    fn program(&self, name: &str, output: &str, code: u8) -> std::io::Result<String> {
        let path = self.0.join(name);
        std::fs::write(self.0.join("out.txt"), output)?;
        let script = format!("#!/bin/sh\ncat out.txt >&2\nexit {code}\n");
        std::fs::write(&path, script)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        Ok(path.display().to_string())
    }

    fn logs(&self) -> std::io::Result<Vec<PathBuf>> {
        let mut logs = Vec::new();
        for entry in std::fs::read_dir(self.0.join("target/run-logs"))? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "log") {
                logs.push(path);
            }
        }
        Ok(logs)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove {}: {error}", self.0.display());
        }
    }
}

#[test]
fn success_is_one_line_and_the_log_has_everything() -> Outcome {
    let dir = Dir::new("success")?;
    let (code, out) = dir.run(&["sh", "-c", "echo one; echo two >&2; echo three"])?;
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(
        out.starts_with("ok: sh -c") && out.contains("3 lines"),
        "{out}"
    );
    let logs = dir.logs()?;
    assert_eq!(std::fs::read_to_string(&logs[0])?, "one\ntwo\nthree\n");
    // The logs never show up as untracked files.
    let status = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(&dir.0)
        .output()?;
    assert_eq!(String::from_utf8(status.stdout)?, "");
    Ok(())
}

#[test]
fn exit_codes_pass_through() -> Outcome {
    let dir = Dir::new("codes")?;
    let (code, out) = dir.run(&["sh", "-c", "echo broke; exit 7"])?;
    assert_eq!(code, 7);
    assert!(out.starts_with("broke\nFAILED exit 7: "), "{out}");
    assert_eq!(dir.run(&["sh", "-c", "kill -9 $$"])?.0, 137);
    assert_eq!(dir.run(&["no-such-program-here"])?.0, 127);
    assert_eq!(dir.run(&[])?.0, 2);
    Ok(())
}

#[test]
fn compile_errors_lose_their_frames() -> Outcome {
    let dir = Dir::new("compile")?;
    let cargo = dir.program(
        "cargo",
        "    Checking a v0.1.0\nerror[E0425]: cannot find value `x`\n --> src/a.rs:1:2\n  |\n1 | x\n  | ^ not found\n\nerror: could not compile `a`\n",
        101,
    )?;
    let (code, out) = dir.run(&[&cargo, "check"])?;
    assert_eq!(code, 101);
    assert!(
        out.starts_with(
            "src/a.rs:1:2 error[E0425]: cannot find value `x`: not found\nFAILED exit 101"
        ),
        "{out}"
    );
    assert_eq!(out.lines().count(), 2, "{out}");
    Ok(())
}

#[test]
fn test_failures_show_name_and_message() -> Outcome {
    let dir = Dir::new("tests")?;
    let cargo = dir.program(
        "cargo",
        "        PASS [   0.004s] (1/2) a good\n        FAIL [   0.004s] (2/2) a bad\n  stderr ───\n\n    thread 'bad' (1) panicked at src/a.rs:3:4:\n    boom\n\n────────────\n     Summary [   0.005s] 2 tests run: 1 passed, 1 failed, 0 skipped\nerror: test run failed\n",
        100,
    )?;
    let (code, out) = dir.run(&[&cargo, "nextest", "run"])?;
    assert_eq!(code, 100);
    assert!(
        out.starts_with("FAIL a bad\n  panicked at src/a.rs:3:4:\n  boom\nFAILED exit 100"),
        "{out}"
    );
    assert!(out.contains("2 tests run: 1 passed, 1 failed"), "{out}");
    Ok(())
}

#[test]
fn git_diff_is_compacted() -> Outcome {
    let dir = Dir::new("diff")?;
    std::fs::write(dir.0.join("a.txt"), "1\n2\n3\n4\n5\n")?;
    let add = Command::new("git")
        .args(["add", "a.txt"])
        .current_dir(&dir.0)
        .status()?;
    assert!(add.success());
    assert!(
        dir.run(&["git", "diff"])?
            .1
            .starts_with("ok: git diff: no differences")
    );
    std::fs::write(dir.0.join("a.txt"), "1\n2\nthree\n4\n5\n")?;
    let (code, out) = dir.run(&["git", "diff"])?;
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "1 files, +1 -1\n== a.txt (+1 -1)\n@1\n 2\n-3\n+three\n 4\n"
    );
    assert_eq!(dir.run(&["git", "diff", "--exit-code"])?.0, 1);
    Ok(())
}

#[test]
fn old_logs_are_pruned() -> Outcome {
    let dir = Dir::new("prune")?;
    for _ in 0..35 {
        dir.run(&["true"])?;
    }
    assert_eq!(dir.logs()?.len(), 31);
    Ok(())
}

#[test]
fn help_fits_fifteen_lines() -> Outcome {
    let dir = Dir::new("help")?;
    let (code, out) = dir.run(&["--help"])?;
    assert_eq!(code, 0);
    assert!(out.lines().count() <= 15);
    for example in [
        "run cargo check",
        "run cargo clippy",
        "run cargo nextest run",
        "run git diff",
    ] {
        assert!(out.contains(example), "{example}");
    }
    Ok(())
}

fn git(dir: &Dir, args: &[&str]) -> std::io::Result<()> {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(&dir.0)
        .status()?;
    assert!(status.success());
    Ok(())
}

#[test]
fn git_status_log_and_show_are_short_unless_flags_are_given() -> Outcome {
    let dir = Dir::new("git")?;
    for n in 0..12 {
        std::fs::write(dir.0.join("a.txt"), format!("{n}\n"))?;
        git(&dir, &["add", "a.txt"])?;
        git(&dir, &["commit", "-qm", &format!("c{n}")])?;
    }
    std::fs::write(dir.0.join("new.txt"), "x")?;
    let (code, out) = dir.run(&["git", "status"])?;
    assert_eq!(code, 0);
    assert!(
        out.contains("?? new.txt") && out.starts_with("## "),
        "{out}"
    );
    let (_, out) = dir.run(&["git", "log"])?;
    assert_eq!(out.lines().count(), 10, "{out}");
    assert!(
        out.lines().next().is_some_and(|l| l.ends_with("c11")),
        "{out}"
    );
    let (_, out) = dir.run(&["git", "log", "-n", "11", "--oneline"])?;
    assert_eq!(out.lines().count(), 11, "{out}");
    let (_, out) = dir.run(&["git", "show"])?;
    assert!(out.contains("a.txt |") && !out.contains("@@"), "{out}");
    let (_, out) = dir.run(&["git", "show", "-p"])?;
    assert!(out.contains("@@"), "{out}");
    Ok(())
}

#[test]
fn git_failures_show_the_error() -> Outcome {
    let dir = Dir::new("giterr")?;
    let (code, out) = dir.run(&["git", "show", "nonexistent"])?;
    assert_ne!(code, 0);
    assert!(
        out.contains("nonexistent") && out.contains("FAILED"),
        "{out}"
    );
    Ok(())
}

#[test]
fn grep_summarises_long_results_and_keeps_failures() -> Outcome {
    let dir = Dir::new("grep")?;
    let lines = "hit\n".repeat(40);
    // Not the directory root: the run's own log is there.
    std::fs::create_dir(dir.0.join("d"))?;
    std::fs::write(dir.0.join("d/a.txt"), lines)?;
    std::fs::write(dir.0.join("d/b.txt"), "hit once\n")?;
    let (code, out) = dir.run(&["grep", "-rn", "hit", "d"])?;
    assert_eq!(code, 0);
    assert!(
        out.starts_with("41 matches in 2 files\n   40 d/a.txt"),
        "{out}"
    );
    assert!(out.contains("cut: 21 more matches"), "{out}");
    let (code, out) = dir.run(&["grep", "-rn", "absent", "d"])?;
    assert_eq!(code, 1);
    assert!(
        out.starts_with("ok: grep -rn absent d: no matches"),
        "{out}"
    );
    let (code, out) = dir.run(&["grep", "x", "missing.txt"])?;
    assert_eq!(code, 2);
    assert!(
        out.contains("missing.txt") && out.contains("FAILED exit 2"),
        "{out}"
    );
    Ok(())
}

#[test]
fn fmt_prints_one_line_when_clean_and_the_files_otherwise() -> Outcome {
    let dir = Dir::new("fmt")?;
    let clean = dir.program("cargo", "", 0)?;
    let (code, out) = dir.run(&[&clean, "fmt"])?;
    assert_eq!(code, 0);
    assert!(out.starts_with("fmt: clean"), "{out}");
    // A stand-in that reports a diff only under `--check`.
    let script = "#!/bin/sh\ncase \"$*\" in *--check*) echo 'Diff in /w/a.rs:3:' >&2; echo 'Diff in /w/b.rs:1:' >&2; exit 1;; esac\nexit 0\n";
    std::fs::create_dir(dir.0.join("bin"))?;
    let path = dir.0.join("bin/cargo");
    std::fs::write(&path, script)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    let (code, out) = dir.run(&[&path.display().to_string(), "fmt"])?;
    assert_eq!(code, 0);
    assert_eq!(out, "fmt: 2 files changed\n/w/a.rs\n/w/b.rs\n");
    let broken = dir.program("cargo", "error: expected item\n", 1)?;
    let (code, out) = dir.run(&[&broken, "fmt"])?;
    assert_eq!(code, 1);
    assert!(
        out.contains("expected item") && out.contains("FAILED exit 1"),
        "{out}"
    );
    Ok(())
}
