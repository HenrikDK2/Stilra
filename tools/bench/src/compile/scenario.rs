//! What gets built: lanes, the scripted one-line edit and the commit prefixes.

use crate::common::json::Json;
use crate::common::{Result, cargo, git};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Source file of workspace crate `name` (`wm`, `stilra-NAME` or `NAME`) inside `root`.
pub fn crate_source(
    root: &Path,
    name: &str,
    build_args: &[String],
    environment: &[(String, String)],
) -> Result<PathBuf> {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .envs(environment.iter().map(|(key, value)| (key, value)))
        .current_dir(root)
        .output()
        .map_err(|error| format!("cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let json = Json::parse(&String::from_utf8_lossy(&output.stdout))?;
    let packages = cargo::parse_packages(&json)?;
    let package = packages
        .iter()
        .find(|p| p.name == name || p.name == format!("stilra-{name}"))
        .ok_or_else(|| format!("no workspace crate {name}"))?;
    let mut command = Command::new("cargo");
    command
        .args([
            "tree",
            "--locked",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .envs(environment.iter().map(|(key, value)| (key, value)))
        .current_dir(root);
    for pair in build_args
        .windows(2)
        .filter(|pair| matches!(pair[0].as_str(), "-p" | "--features"))
    {
        command.args(pair);
    }

    let tree = command
        .output()
        .map_err(|error| format!("cargo tree: {error}"))?;
    if !tree.status.success() {
        return Err(format!(
            "cargo tree: {}",
            String::from_utf8_lossy(&tree.stderr)
        ));
    }

    let tree = String::from_utf8_lossy(&tree.stdout);
    if !in_build(&tree, &package.name, package.directory()) {
        return Err(format!(
            "--touch {name} is outside the selected build's normal and build dependencies"
        ));
    }

    ["lib", "bin"]
        .iter()
        .find_map(|kind| {
            json.get("packages")
                .items()
                .iter()
                .find(|value| value.get("name").as_str() == Some(package.name.as_str()))?
                .get("targets")
                .items()
                .iter()
                .find(|target| {
                    target
                        .get("kind")
                        .items()
                        .iter()
                        .any(|value| value.as_str() == Some(kind))
                })?
                .get("src_path")
                .as_str()
                .map(PathBuf::from)
        })
        .ok_or_else(|| format!("{name} has no library or binary source"))
}

fn in_build(tree: &str, name: &str, directory: &Path) -> bool {
    let location = format!(" ({})", directory.display());
    tree.lines().any(|line| {
        line.split_whitespace().next() == Some(name)
            && line
                .strip_suffix(" (*)")
                .unwrap_or(line)
                .ends_with(&location)
    })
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

/// Keep the lane's original bytes through failed or interrupted measurements.
pub struct Original {
    pub file: PathBuf,
    bytes: Option<Vec<u8>>,
}

impl Original {
    pub fn read(file: PathBuf) -> Result<Self> {
        let bytes = fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        Ok(Self {
            file,
            bytes: Some(bytes),
        })
    }

    pub fn restore(&mut self) -> Result<()> {
        if let Some(bytes) = &self.bytes {
            fs::write(&self.file, bytes)
                .map_err(|error| format!("restore {}: {error}", self.file.display()))?;
            self.bytes = None;
        }
        Ok(())
    }
}

impl Drop for Original {
    fn drop(&mut self) {
        if let Err(error) = self.restore() {
            eprintln!("{error}");
        }
    }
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
    fn touch_must_be_in_the_exact_selected_build_closure() {
        let tree = "wm v1.0.0 (/repo with space/wm)\nwire v1.0.0 (/repo with space/wire) (*)\n";
        assert!(in_build(tree, "wire", Path::new("/repo with space/wire")));
        assert!(!in_build(tree, "wire", Path::new("/unrelated/wire")));
        assert!(!in_build(
            tree,
            "panel",
            Path::new("/repo with space/panel")
        ));
    }

    #[test]
    fn a_failed_measurement_restores_the_original_bytes() {
        let dir = crate::fixture_io::Scratch::new("compile-rollback").unwrap();
        let file = dir.path().join("lib.rs");
        let text = b"pub fn run() {}\r\n";
        fs::write(&file, text).unwrap();
        let original = Original::read(file.clone()).unwrap();
        edit(&file, 1).unwrap();
        drop(original);
        assert_eq!(fs::read(&file).unwrap(), text);
    }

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
