//! What gets built: lanes, the scripted one-line edit and the commit prefixes.

use crate::common::json::Json;
use crate::common::{Result, cargo, git};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Source file of workspace crate `name` (`wm`, `stilra-NAME` or `NAME`) inside `root`.
pub fn crate_source(root: &Path, name: &str) -> Result<PathBuf> {
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(root)
        .output()
        .map_err(|error| format!("cargo metadata: {error}"))?;
    let json = Json::parse(&String::from_utf8_lossy(&out.stdout))?;
    let packages = cargo::parse_packages(&json)?;
    let package = packages
        .iter()
        .find(|p| p.name == name || p.name == format!("stilra-{name}"))
        .ok_or_else(|| format!("no workspace crate {name}"))?;
    ["lib.rs", "main.rs"]
        .iter()
        .map(|file| package.directory().join("src").join(file))
        .find(|path| path.is_file())
        .ok_or_else(|| format!("{name} has no src/lib.rs or src/main.rs"))
}

const MARK: &str = "const COMPILE_BENCH_EDIT: u32 = ";

/// Make the one-line edit `n` in `file`: a new item first, then a changed value, so every edit
/// differs from the last without a revert and rebuild in between.
pub fn edit(file: &Path, n: usize) -> Result<()> {
    let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| !line.starts_with(MARK))
        .collect();
    let mut out = kept.join("\n");
    let _ = write!(out, "\n{MARK}{n};\n");
    fs::write(file, out).map_err(|e| format!("{}: {e}", file.display()))
}

/// Undo [`edit`]s in the lane.
pub fn revert(root: &Path, file: &Path) -> Result<()> {
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["checkout", "--quiet", "--"])
        .arg(file)
        .status()
        .map_err(|e| format!("git: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or("git checkout failed".into())
}

/// Commits `base..head`, oldest first, as (short sha, subject).
pub fn commits(base: &str, head: &str) -> Result<Vec<(String, String)>> {
    let text = git::output(&[
        "log",
        "--reverse",
        "--format=%h\t%s",
        &format!("{base}..{head}"),
    ])?;
    Ok(text
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(sha, subject)| (sha.to_owned(), subject.to_owned()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_replace_the_previous_edit() {
        let file =
            std::env::temp_dir().join(format!("compile-bench-edit-{}.rs", std::process::id()));
        fs::write(&file, "fn main() {}\n").unwrap();
        edit(&file, 1).unwrap();
        edit(&file, 2).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text, format!("fn main() {{}}\n{MARK}2;\n"));
        let _ = fs::remove_file(&file);
    }
}
