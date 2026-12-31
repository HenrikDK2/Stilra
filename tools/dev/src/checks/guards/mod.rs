//! `check-guards`: structural guard rails that need no build.
//!
//! - crate size: runtime crates <= 5,000 src/ lines (shrink-only caps); tools/harnesses advisory
//! - stored files: no images, frame dumps, profile bundles or plan documents in git
//! - sockets: product code binds Unix sockets only through `stilra_os::private_socket`
//! - error convention: public product functions do not return `Result<_, String>` (ratchet)
//! - journey risk: every journey case names the failure it catches
//!
//! `check-guards --baseline` rewrites the error-convention baseline.

mod errors;
mod files;
mod risk;
mod size;
mod sockets;

use crate::common::{Result, finish, git, repo};
use std::path::Path;
use std::process::ExitCode;
use std::sync::OnceLock;

/// A source file: repo-relative name and text.
pub type Source = (String, String);

fn read_source(root: &Path, name: String) -> Result<Option<Source>> {
    let path = root.join(&name);
    let report = |error| format!("{name}: {error}");
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(report(error)),
    };
    if metadata.is_dir() {
        return Ok(None);
    }

    if !metadata.is_file()
        && !(metadata.is_symlink() && std::fs::metadata(&path).map_err(report)?.is_file())
    {
        return Err(format!("{name}: expected a regular Rust source file"));
    }

    let text = std::fs::read_to_string(path).map_err(report)?;

    Ok(Some((name, text)))
}

/// Every working-tree Rust file under packages, libs and tools, read once per run.
fn all_sources() -> Result<&'static [Source]> {
    static SOURCES: OnceLock<Vec<Source>> = OnceLock::new();

    if let Some(found) = SOURCES.get() {
        return Ok(found);
    }

    let names = git::working_files(&["packages", "libs", "tools"])?;
    let sources = names
        .into_iter()
        .filter(|name| name.ends_with(".rs"))
        .filter_map(|name| read_source(repo::root(), name).transpose())
        .collect::<Result<Vec<_>>>()?;

    Ok(SOURCES.get_or_init(|| sources))
}

/// Working-tree Rust files under the directories `roots`, with their text.
pub fn rust_sources(roots: &[&str]) -> Result<Vec<&'static Source>> {
    Ok(all_sources()?
        .iter()
        .filter(|(name, _)| {
            roots
                .iter()
                .any(|root| name.starts_with(&format!("{root}/")))
        })
        .collect())
}

/// Shipped code: not a test, example, bench, test-harness crate or the compositor bench.
pub fn is_product(name: &str) -> bool {
    let parts: Vec<&str> = name.split('/').collect();
    let file = parts.last().copied().unwrap_or_default();
    let test_file = file == "tests.rs" || file.ends_with("_tests.rs");

    !test_file
        && !parts
            .iter()
            .any(|part| ["tests", "examples", "benches", "testing"].contains(part))
        && !name.starts_with("libs/support/")
        && !name.starts_with("packages/stilra-wm/bench/")
}

/// Lines of `text` that are not comments, with their one-based numbers.
pub fn code_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .map(|(index, line)| (index + 1, line))
}

pub use size::table as crate_sizes;

pub fn run(args: &[String]) -> ExitCode {
    finish(check(args))
}

fn check(args: &[String]) -> Result<()> {
    let update = match args {
        [] => false,
        [flag] if flag == "--baseline" => true,
        _ => return Err("usage: check-guards [--baseline]".to_string()),
    };

    let mut problems = Vec::new();

    problems.extend(size::check()?);
    problems.extend(files::check()?);
    problems.extend(sockets::check()?);
    problems.extend(risk::check()?);
    problems.extend(errors::check(update)?);

    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("guard rails:\n  {}", problems.join("\n  ")))
    }
}

#[cfg(test)]
mod source_tests {
    use super::*;
    use crate::common::testing::TempDir;

    #[test]
    fn unreadable_source_is_distinct_from_a_deleted_path() {
        let fixture = TempDir::new("guard-sources");
        let root = fixture.path();
        assert!(read_source(root, "deleted.rs".into()).unwrap().is_none());
        std::os::unix::fs::symlink("missing", fixture.join("broken.rs")).unwrap();
        assert!(
            read_source(root, "broken.rs".into())
                .unwrap_err()
                .contains("broken.rs")
        );
        fixture.write("invalid.rs", [0xff]);
        assert!(
            read_source(root, "invalid.rs".into())
                .unwrap_err()
                .contains("invalid.rs")
        );
        fixture.write("usable.rs", "fn main() {}\n");
        assert_eq!(
            read_source(root, "usable.rs".into()).unwrap().unwrap().1,
            "fn main() {}\n"
        );
    }
}
