//! `mutate FILE:LINE OLD NEW -- TEST_ARGS...`: make one edit in a scratch copy of the
//! worktree, run the tests there, say whether they caught it, and undo the edit.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Outcome, cargo, root, say, sayln, spawn, split_command};

/// Output lines of the test run shown.
const SHOWN: usize = 15;
/// nextest's exit code when tests ran and some failed.
const TESTS_FAILED: i32 = 100;

/// `FILE:LINE` with a 1-based line.
fn target(spec: &str) -> Result<(&str, usize), String> {
    let (file, line) = spec
        .rsplit_once(':')
        .ok_or_else(|| format!("`{spec}` is not FILE:LINE"))?;
    let line = line
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("`{line}` is not a line number"))?;
    Ok((file, line))
}

/// `text` with `old` replaced by `new` on line `line`, where it must occur exactly once.
pub fn apply(text: &str, line: usize, old: &str, new: &str) -> Result<String, String> {
    if old.is_empty() || old == new {
        return Err("OLD must be non-empty and differ from NEW".to_string());
    }
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let count = lines.len();
    let slot = lines
        .get_mut(line - 1)
        .ok_or_else(|| format!("line {line} is past the end ({count} lines)"))?;
    match slot.matches(old).count() {
        1 => *slot = slot.replacen(old, new, 1),
        n => {
            return Err(format!(
                "`{old}` occurs {n} times on line {line}: {}",
                slot.trim_end()
            ));
        }
    }
    Ok(lines.concat())
}

/// Tracked and untracked, not ignored, files of the worktree at `root`. Submodules are listed
/// as one folder each and stay out: they hold no code of the workspace.
pub(crate) fn listed(root: &Path) -> Result<BTreeSet<String>, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git ls-files: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let text = String::from_utf8(out.stdout).map_err(|_| "a file name is not UTF-8")?;
    Ok(text
        .split('\0')
        .filter(|p| !p.is_empty() && !root.join(p).is_dir())
        .map(str::to_string)
        .collect())
}

fn io(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

/// Makes `copy` hold the same `files` as `from`, writing only those that differ so
/// cargo rebuilds only what changed. Removes what an earlier sync left that is now gone.
pub fn sync(from: &Path, copy: &Path, files: &BTreeSet<String>) -> Result<usize, String> {
    let manifest = copy.join(".kit-files");
    let earlier = match fs::read_to_string(&manifest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        read => read.map_err(io(&manifest))?,
    };
    let mut written = 0;
    for file in files {
        let (source, dest) = (from.join(file), copy.join(file));
        let bytes = match fs::read(&source) {
            // A tracked file deleted in the worktree.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            read => read.map_err(io(&source))?,
        };
        if fs::read(&dest).ok().as_ref() != Some(&bytes) {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(io(parent))?;
            }
            fs::write(&dest, &bytes).map_err(io(&dest))?;
            let mode = fs::metadata(&source).map_err(io(&source))?.permissions();
            fs::set_permissions(&dest, mode).map_err(io(&dest))?;
            written += 1;
        }
    }
    for gone in earlier
        .lines()
        .filter(|f| !files.contains(*f) || !from.join(f).exists())
    {
        let dest = copy.join(gone);
        if dest.exists() {
            fs::remove_file(&dest).map_err(io(&dest))?;
        }
    }
    let list: Vec<&str> = files.iter().map(String::as_str).collect();
    fs::write(&manifest, list.join("\n")).map_err(io(&manifest))?;
    Ok(written)
}

/// The file's path relative to the worktree, from a path relative to the current folder.
fn relative(root: &Path, file: &str) -> Result<String, String> {
    let full = fs::canonicalize(file).map_err(|e| format!("{file}: {e}"))?;
    let base = fs::canonicalize(root).map_err(io(root))?;
    full.strip_prefix(&base)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|_| format!("{file} is outside the worktree {}", root.display()))
}

/// What the tests' exit code says about the edit, and kit's exit code for it.
pub fn verdict(code: i32) -> (&'static str, u8) {
    match code {
        TESTS_FAILED => ("KILLED: the tests caught the edit", 0),
        0 => (
            "SURVIVED: the tests pass with the edit; add a test that fails",
            1,
        ),
        _ => (
            "UNDECIDED: the edit did not build or the run broke; see the output",
            3,
        ),
    }
}

/// Makes `copy` a repository root of its own. The tools look upwards for `.git`; without one
/// they would find the worktree around the copy and test that, where the edit is missing.
pub(crate) fn own_root(copy: &Path) -> Result<(), String> {
    if copy.join(".git").exists() {
        return Ok(());
    }
    let made = Command::new("git")
        .args(["init", "--quiet"])
        .arg(copy)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if made.status.success() {
        return Ok(());
    }
    Err(format!(
        "git init: {}",
        String::from_utf8_lossy(&made.stderr).trim()
    ))
}

/// Runs the tests of the scratch copy in the sandbox and build of `test-crates`.
fn test(root: &Path, copy: &Path, test_args: &[String]) -> Result<(i32, String), String> {
    let log = spawn::log_path(root, "mutate")?;
    let mut command = Command::new(root.join("tools/scripts/dev/sandbox"));
    command.current_dir(copy).args(cargo::given(test_args));
    spawn::logged(&mut command, &log)
}

pub fn main(args: &[String], out: &mut String) -> Outcome {
    let (change, test_args) = split_command(args)?;
    let [spec, old, new] = change else {
        return Err("usage: just mutate FILE:LINE OLD NEW -- TEST_ARGS...".to_string());
    };
    let root = root()?;
    let (file, line) = target(spec)?;
    let file = relative(&root, file)?;
    let copy: PathBuf = root.join("target/mutate/tree");
    fs::create_dir_all(&copy).map_err(io(&copy))?;
    let lock_path = root.join("target/mutate/lock");
    let lock = fs::File::create(&lock_path).map_err(io(&lock_path))?;
    lock.lock().map_err(io(&lock_path))?;
    own_root(&copy)?;
    sync(&root, &copy, &listed(&root)?)?;
    let dest = copy.join(&file);
    let original = fs::read_to_string(&dest).map_err(io(&dest))?;
    let mutated = apply(&original, line, old, new)?;
    fs::write(&dest, mutated).map_err(io(&dest))?;
    let result = test(&root, &copy, test_args);
    fs::write(&dest, &original).map_err(io(&dest))?;
    let (code, text) = result?;
    let (said, exit) = verdict(code);
    sayln!(out, "mutate: {file}:{line} `{old}` -> `{new}`\n{said}");
    say!(out, "{}", spawn::tail(&text, SHOWN));
    Ok(exit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_and_line() {
        assert_eq!(target("a/b.rs:12"), Ok(("a/b.rs", 12)));
        assert!(target("a/b.rs").is_err());
        assert!(target("a/b.rs:0").is_err());
        assert!(target("a/b.rs:x").is_err());
    }

    #[test]
    fn edits_one_occurrence_on_the_line() {
        let text = "a < b\nif a < b {\n";
        assert_eq!(
            apply(text, 2, "<", "<="),
            Ok("a < b\nif a <= b {\n".to_string())
        );
        assert_eq!(apply("x\r\ny", 1, "x", "z"), Ok("z\r\ny".to_string()));
    }

    #[test]
    fn refuses_ambiguous_or_missing_edits() {
        assert!(
            apply("a + a\n", 1, "a", "b")
                .unwrap_err()
                .contains("2 times")
        );
        assert!(apply("a\n", 1, "c", "b").unwrap_err().contains("0 times"));
        assert!(
            apply("a\n", 2, "a", "b")
                .unwrap_err()
                .contains("past the end")
        );
        assert!(apply("a\n", 1, "", "b").is_err());
        assert!(apply("a\n", 1, "a", "a").is_err());
    }

    #[test]
    fn only_a_test_failure_kills() {
        assert_eq!(verdict(100).1, 0);
        assert_eq!(verdict(0).1, 1);
        assert_eq!(verdict(101).1, 3);
    }

    #[test]
    fn sync_writes_changes_and_removes_what_went() {
        let dir = std::env::temp_dir().join(format!("kit-sync-{}", std::process::id()));
        let (from, copy) = (dir.join("from"), dir.join("copy"));
        fs::create_dir_all(from.join("d")).unwrap();
        fs::write(from.join("d/a"), "1").unwrap();
        fs::write(from.join("b"), "2").unwrap();
        let both: BTreeSet<String> = ["d/a".into(), "b".into()].into();
        assert_eq!(sync(&from, &copy, &both).unwrap(), 2);
        assert_eq!(sync(&from, &copy, &both).unwrap(), 0);
        fs::write(from.join("d/a"), "3").unwrap();
        fs::remove_file(from.join("b")).unwrap();
        let one: BTreeSet<String> = ["d/a".into()].into();
        assert_eq!(sync(&from, &copy, &one).unwrap(), 1);
        assert_eq!(fs::read_to_string(copy.join("d/a")).unwrap(), "3");
        assert!(!copy.join("b").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sync_fails_on_an_unreadable_file_with_its_path() {
        let dir = std::env::temp_dir().join(format!("kit-unreadable-{}", std::process::id()));
        let (from, copy) = (dir.join("from"), dir.join("copy"));
        // Reading a folder as a file fails with something other than "not found".
        fs::create_dir_all(from.join("x")).unwrap();
        let listed: BTreeSet<String> = ["x".into()].into();
        let error = sync(&from, &copy, &listed).unwrap_err();
        fs::remove_dir_all(&dir).unwrap();
        assert!(
            error.starts_with(&from.join("x").display().to_string()),
            "{error}"
        );
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    }

    #[test]
    fn a_submodule_is_not_listed_as_a_file() {
        let dir = std::env::temp_dir().join(format!("kit-submodule-{}", std::process::id()));
        let inner = dir.join("module");
        fs::create_dir_all(&inner).unwrap();
        for repo in [&dir, &inner] {
            git(repo, &["init", "--quiet"]);
            fs::write(repo.join("a"), "1").unwrap();
            git(repo, &["add", "a"]);
            git(repo, &["commit", "--quiet", "-m", "a"]);
        }
        git(
            &dir,
            &["-c", "advice.addEmbeddedRepo=false", "add", "module"],
        );
        let found = listed(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, ["a".to_string()].into());
    }

    #[test]
    fn the_copy_is_its_own_repository_root() {
        let dir = std::env::temp_dir().join(format!("kit-root-{}", std::process::id()));
        let copy = dir.join("target/mutate/tree");
        fs::create_dir_all(&copy).unwrap();
        git(&dir, &["init", "--quiet"]);
        own_root(&copy).unwrap();
        own_root(&copy).unwrap();
        let found = copy.ancestors().find(|d| d.join(".git").exists());
        assert_eq!(found, Some(copy.as_path()));
        fs::remove_dir_all(&dir).unwrap();
    }
}
