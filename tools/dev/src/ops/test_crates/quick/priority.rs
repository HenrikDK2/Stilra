//! Ordering hints only. Project settings and process isolation stay with nextest.
use super::{Names, Result};
use crate::ops::util::target_dir;
use std::path::{Path, PathBuf};

fn identifier(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | ':' | '-'))
}

fn failures(text: &str, selected: &Names) -> Names {
    let Some((_, tail)) = text.rsplit_once("\n     Summary [") else {
        return Names::new();
    };

    let mut hints = Names::new();
    for row in tail.lines().skip(1) {
        let Some((status, detail)) = row.split_once(" [") else {
            continue;
        };

        if !matches!(
            status.trim(),
            "FAIL" | "TIMEOUT" | "LEAK-FAIL" | "FAIL + LEAK" | "ABORT"
        ) && !status.trim().starts_with("SIG")
        {
            continue;
        }

        let Some((_, entry)) = detail.split_once("] ") else {
            continue;
        };

        let entry = entry
            .strip_prefix('(')
            .and_then(|s| s.split_once(") "))
            .map_or(entry, |(_, entry)| entry);
        let Some((binary, name)) = entry.split_once(' ') else {
            continue;
        };

        let package = binary.split("::").next().unwrap_or_default();
        if selected.contains(package) && identifier(package) && identifier(name) {
            // A removed binary ID makes nextest reject an override. Same-named sibling
            // tests can share this priority without changing the selected set.
            hints.insert(format!("(package(={package}) & test(={name}))"));
        }
    }

    hints
}

fn priority(hints: Names, rank: u8) -> String {
    if hints.is_empty() {
        return String::new();
    }

    let expression = hints.into_iter().collect::<Vec<_>>().join(" | ");
    format!("[[profile.default.overrides]]\nfilter = '{expression}'\npriority = {rank}\n")
}

pub(super) fn settings(label: &str, selected: &Names, changes: &Names) -> String {
    let logs = target_dir().join("logs");
    let latest = [format!("{label}.log"), "test-crates.log".into()]
        .into_iter()
        .map(|name| logs.join(name))
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .max();
    let text = latest
        .and_then(|(_, path)| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let mut config = priority(failures(&text, selected), 100);
    if label == "quick-owners" {
        let modules = changes
            .iter()
            .filter_map(|path| Path::new(path).file_stem()?.to_str())
            .filter(|stem| identifier(stem) && !matches!(*stem, "lib" | "main" | "mod" | "tests"))
            .map(|stem| format!("test({stem}::)"))
            .collect();
        config.push_str(&priority(modules, 50));
    }
    config
}

pub(super) struct Config {
    pub(super) path: Option<PathBuf>,
}

impl Config {
    pub(super) fn new(order: &str) -> Result<Self> {
        if order.is_empty() {
            return Ok(Self { path: None });
        }

        let directory = std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(target_dir());
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let path = directory.join(format!("quick-order-{}.toml", std::process::id()));
        std::fs::write(&path, order).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self { path: Some(path) })
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_completed_failure_summaries_affect_priority() {
        let selected = Names::from(["owner".into()]);
        let mut text = "\n        FAIL [1s] owner before\n".to_string();
        assert!(failures(&text, &selected).is_empty());
        text.push_str("     Summary [2s] 4 tests run\n        FAIL [1s] (1/4) owner::all selection::exact\n     TIMEOUT [1s] other absent\n     SIGABRT [1s] owner crashed\n        FAIL [1s] owner invalid'filter\n");
        assert_eq!(
            failures(&text, &selected),
            Names::from([
                "(package(=owner) & test(=selection::exact))".into(),
                "(package(=owner) & test(=crashed))".into()
            ])
        );
        text.push_str("     Summary [1s] 2 tests passed\n");
        assert!(failures(&text, &selected).is_empty());
    }
}
