//! `check-guards`: structural guard rails that need no build.
//!
//! - crate size: advisory targets; keep architectural boundaries, not forced splits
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

pub fn read(name: &str) -> String {
    let bytes = std::fs::read(repo::root().join(name)).unwrap_or_default();

    String::from_utf8_lossy(&bytes).into_owned()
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
        .filter(|name| name.ends_with(".rs") && Path::new(name).is_file())
        .map(|name| {
            let text = read(&name);

            (name, text)
        })
        .collect();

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
        && !name.starts_with("packages/stilra-wm/wm-bench/")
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

    size::report()?;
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
