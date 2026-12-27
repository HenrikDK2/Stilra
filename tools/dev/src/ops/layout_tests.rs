//! `layout --tests WORD`: test files, journeys and owning doc of the crates matching WORD.

use super::agent_routes;
use super::test_packages::packages;
use crate::common::cargo::Package;
use crate::common::scan::files_with_extension;
use crate::common::{Result, repo};
use std::path::Path;

fn matches(package: &Package, root: &Path, word: &str) -> bool {
    let word = word.to_lowercase();
    let dir = package
        .directory()
        .strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .unwrap_or("");
    package.name.to_lowercase().contains(&word) || dir.to_lowercase().contains(&word)
}

/// Lines for one crate: its test files, journey files and owning doc.
fn report(package: &Package, root: &Path) -> Result<Vec<String>> {
    let dir = package
        .directory()
        .strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .unwrap_or("")
        .to_string();
    let tests = package.directory().join("tests");
    let files = if tests
        .try_exists()
        .map_err(|e| format!("{}: {e}", tests.display()))?
    {
        files_with_extension(&tests, "rs")?
    } else {
        Vec::new()
    };

    let names = files
        .iter()
        .filter_map(|file| file.strip_prefix(package.directory()).ok())
        .filter_map(|rel| rel.to_str().map(str::to_string));
    let (journeys, tests): (Vec<String>, Vec<String>) = names.partition(|name| {
        Path::new(name)
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("journey_"))
    });
    let doc = agent_routes::for_path(&dir)
        .first()
        .copied()
        .unwrap_or("none; search docs/reference/source-map.md");
    let show = |items: &[String]| {
        if items.is_empty() {
            "none".to_string()
        } else {
            items.join(" ")
        }
    };

    Ok(vec![
        format!("{} ({dir})", package.name),
        format!("  tests: {}", show(&tests)),
        format!("  journeys: {}", show(&journeys)),
        format!("  doc: {doc}"),
    ])
}

pub fn run(word: &str) -> Result<()> {
    let list = packages()?;
    let root = repo::root();
    let crates: Vec<&Package> = list.iter().filter(|p| matches(p, root, word)).collect();

    if crates.is_empty() {
        return Err(format!(
            "No crate matches {word}. Search docs/reference/source-map.md."
        ));
    }

    for package in crates {
        for line in report(package, root)? {
            println!("{line}");
        }
    }

    Ok(())
}
