//! `just prune` against a throwaway repository with worktrees of every kind.

use std::path::{Path, PathBuf};
use std::process::Command;

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn git(dir: &Path, args: &[&str]) -> std::io::Result<()> {
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .status()?;
    assert!(status.success(), "git {args:?}");
    Ok(())
}

/// Make everything under `dir` look three days old.
fn age(dir: &Path) -> std::io::Result<()> {
    let status = Command::new("find")
        .arg(dir)
        .args([
            "-name",
            ".git",
            "-prune",
            "-o",
            "-exec",
            "touch",
            "-d",
            "3 days ago",
            "{}",
            "+",
        ])
        .status()?;
    assert!(status.success());
    Ok(())
}

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("prune-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        git(&dir, &["init", "-q"])?;
        std::fs::write(dir.join("a.txt"), "x")?;
        std::fs::write(dir.join(".gitignore"), "target\n.worktrees\n")?;
        git(&dir, &["add", "a.txt", ".gitignore"])?;
        git(&dir, &["commit", "-qm", "first"])?;
        Ok(Self(dir))
    }

    /// A worktree on its own branch, with an incremental directory; `ahead` adds a commit.
    fn tree(&self, name: &str, ahead: bool) -> std::io::Result<PathBuf> {
        let path = self.0.join(".worktrees").join(name);
        git(
            &self.0,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                name,
                &path.display().to_string(),
            ],
        )?;
        if ahead {
            std::fs::write(path.join("b.txt"), name)?;
            git(&path, &["add", "b.txt"])?;
            git(&path, &["commit", "-qm", name])?;
        }
        let inc = path.join("target/debug/incremental");
        std::fs::create_dir_all(&inc)?;
        std::fs::write(inc.join("blob"), vec![0u8; 2 * 1024 * 1024])?;
        std::fs::create_dir_all(path.join("target/debug/deps"))?;
        std::fs::write(path.join("target/debug/deps/blob"), "d")?;
        for other in ["run-logs", "race-1"] {
            std::fs::create_dir_all(path.join("target").join(other))?;
        }
        std::fs::write(path.join("target/run-logs/l.log"), "l")?;
        std::fs::write(path.join("target/race-1/x"), "r")?;
        std::fs::create_dir_all(path.join("target/release"))?;
        std::fs::write(path.join("target/release/keep"), "k")?;
        Ok(path)
    }

    fn prune(&self, args: &[&str]) -> std::io::Result<(i32, String)> {
        self.prune_with(args, |_| {})
    }

    fn prune_with(
        &self,
        args: &[&str],
        configure: impl FnOnce(&mut Command),
    ) -> std::io::Result<(i32, String)> {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../prune");
        let mut command = Command::new(script);
        command.args(args).current_dir(&self.0);
        configure(&mut command);
        let out = command.output()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        Ok((out.status.code().unwrap_or(-1), text))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove {}: {error}", self.0.display());
        }
    }
}

#[test]
fn dry_run_lists_and_changes_nothing_then_yes_acts() -> Outcome {
    let repo = Repo::new("main")?;
    // Merged: its branch is behind or at main. Make it merged by merging after it is idle.
    let merged = repo.tree("merged", true)?;
    git(&repo.0, &["merge", "-q", "merged"])?;
    let dirty = repo.tree("dirty", false)?;
    std::fs::write(dirty.join("untracked.txt"), "u")?;
    let stale = repo.tree("stale", true)?;
    let fresh = repo.tree("fresh", true)?;
    let page = repo.tree("page", false)?;
    for tree in [&merged, &dirty, &stale, &page] {
        age(tree)?;
    }

    let (code, out) = repo.prune(&[])?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("remove merged:"), "{out}");
    assert!(
        out.contains("trim   stale: target/debug and target/tmp"),
        "{out}"
    );
    assert!(
        out.contains("trim   dirty: target/debug and target/tmp"),
        "{out}"
    );
    assert!(out.contains("keep   fresh: changed within 12 h"), "{out}");
    assert!(!out.contains("page"), "{out}");
    assert!(out.contains("would free 0.0"), "{out}");
    assert!(merged.exists() && stale.join("target/debug/incremental").exists());

    let (code, out) = repo.prune(&["--yes"])?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("freed 0.0"), "{out}");
    assert!(!merged.exists(), "merged worktree removed");
    let branches = Command::new("git")
        .args(["branch", "--list", "merged"])
        .current_dir(&repo.0)
        .output()?;
    assert!(String::from_utf8_lossy(&branches.stdout).contains("merged"));
    assert!(dirty.join("untracked.txt").exists(), "dirty worktree kept");
    assert!(!stale.join("target/debug/incremental").exists());
    assert!(
        stale.join("target/release/keep").exists(),
        "only incremental and tmp go"
    );
    assert!(stale.join("b.txt").exists());
    assert!(
        fresh.join("target/debug/incremental").exists(),
        "recent work untouched"
    );
    assert!(
        page.join("target/debug/incremental").exists(),
        "page untouched"
    );
    Ok(())
}

#[test]
fn bad_arguments_fail() -> Outcome {
    let repo = Repo::new("args")?;
    assert_eq!(repo.prune(&["--hours", "x"])?.0, 2);
    for octal in [
        "08",
        "09",
        "018",
        "00",
        "-1",
        "1000000",
        "307445734561825861",
    ] {
        let (code, out) = repo.prune(&["--hours", octal])?;
        assert_eq!(code, 2, "{octal}: {out}");
        assert!(out.contains("prune: --hours"), "{octal}: {out}");
    }
    let (code, out) = repo.prune(&["--hours", "0"])?;
    assert_eq!(code, 2);
    assert!(out.contains("at least 1"), "{out}");
    let (code, out) = repo.prune(&["--hours"])?;
    assert_eq!(code, 2);
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(out.contains("needs a number"), "{out}");
    assert_eq!(repo.prune(&["--nope"])?.0, 2);
    let (code, out) = repo.prune(&["--help"])?;
    assert_eq!(code, 0);
    assert!(out.contains("dry run"));
    Ok(())
}

#[test]
fn ignored_and_hidden_untracked_files_stop_removal() -> Outcome {
    let repo = Repo::new("local")?;
    git(&repo.0, &["config", "status.showUntrackedFiles", "no"])?;
    std::fs::write(repo.0.join(".gitignore"), "target\n.worktrees\n*.local\n")?;
    git(&repo.0, &["commit", "-qam", "ignore"])?;
    let ignored = repo.tree("ignored", true)?;
    std::fs::write(ignored.join("notes.local"), "keep me")?;
    let hidden = repo.tree("hidden", false)?;
    std::fs::write(hidden.join("scratch.txt"), "keep me")?;
    git(&repo.0, &["merge", "-q", "ignored"])?;
    for tree in [&ignored, &hidden] {
        age(tree)?;
    }
    let (code, out) = repo.prune(&["--yes"])?;
    assert_eq!(code, 0, "{out}");
    assert!(ignored.join("notes.local").exists(), "{out}");
    assert!(hidden.join("scratch.txt").exists(), "{out}");
    assert!(!out.contains("remove"), "{out}");
    Ok(())
}

#[test]
fn a_failure_while_looking_stops_instead_of_meaning_idle_or_clean() -> Outcome {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new("broken")?;
    let locked = repo.tree("locked", true)?;
    age(&locked)?;
    // A `find` that ends as at a directory it may not read. Root may read every directory.
    let bin = repo.0.join("target/bin");
    std::fs::create_dir_all(&bin)?;
    let find = bin.join("find");
    std::fs::write(
        &find,
        "#!/bin/sh\nPATH=${PATH#*:} find \"$@\"\necho 'find: closed: Permission denied' >&2\nexit 1\n",
    )?;
    std::fs::set_permissions(&find, std::fs::Permissions::from_mode(0o755))?;
    let mut path = bin.into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    let (code, out) = repo.prune_with(&["--yes"], |command| {
        command.env("PATH", path);
    })?;
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("prune: cannot search"), "{out}");
    assert!(locked.join("target/debug/incremental").exists(), "{out}");
    assert!(!out.contains("trim") && !out.contains("freed"), "{out}");

    // `git status` fails in this one: its index is garbage.
    let broken = repo.tree("broken", false)?;
    std::fs::write(repo.0.join(".git/worktrees/broken/index"), "garbage")?;
    age(&broken)?;
    std::fs::remove_dir_all(&locked)?;
    git(&repo.0, &["worktree", "prune"])?;
    let (code, out) = repo.prune(&["--yes"])?;
    assert_ne!(code, 0, "{out}");
    assert!(broken.exists(), "{out}");
    assert!(out.contains("skip   broken: git status failed"), "{out}");
    assert!(!out.contains("clean"), "{out}");
    Ok(())
}

#[path = "prune/guardrails.rs"]
mod guardrails;
