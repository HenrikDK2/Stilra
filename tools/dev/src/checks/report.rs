//! One failure format for every check: `FILE:LINE rule-id: problem. Fix: <what to do> (<doc#anchor>)`.
//! Checks build their findings here so each message names the place, the rule, the fix and the
//! document that states the rule.

use crate::common::repo;
use std::path::Path;

/// Where the coding rules for names, ownership and contracts are written.
pub const STYLE: &str = "docs/development/coding-style.md#code-and-ownership";
/// Where the sys-wrapper and crate-contract rules are written.
pub const CONTRACTS: &str = "docs/development/architecture.md#contracts";

/// One finding. `location` is `FILE:LINE` (see `locate`); `problem` and `fix` are phrases
/// without a final period.
pub fn finding(location: &str, rule: &str, problem: &str, fix: &str, doc: &str) -> String {
    format!("{location} {rule}: {problem}. Fix: {fix} ({doc})")
}

/// Repo-relative `FILE:LINE` of the first line of `path` matching `matches`; line 1 when none.
fn at(path: &Path, matches: impl Fn(&str) -> bool) -> String {
    let line = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| text.lines().position(|line| matches(line)))
        .map_or(1, |index| index + 1);
    let file = repo::relative(path).unwrap_or(path);

    format!("{}:{line}", file.display())
}

/// `FILE:LINE` of the first line of the repo file `file` containing `needle`; line 1 if absent.
pub fn locate(file: &str, needle: &str) -> String {
    locate_any(file, &[needle])
}

/// `FILE:LINE` of the first line of `file` containing any of `needles`; line 1 if none.
pub fn locate_any(file: &str, needles: &[&str]) -> String {
    at(&repo::root().join(file), |line| {
        needles.iter().any(|needle| line.contains(needle))
    })
}

/// `FILE:LINE` of the first TOML key line for `key` in `manifest` (`key = ...`, `key.workspace`,
/// `key.path`); line 1 when absent. Unlike `locate`, `stilra-sys` never matches `stilra-sys-x`.
pub fn locate_key(manifest: &Path, key: &str) -> String {
    at(manifest, |line| {
        line.trim_start()
            .strip_prefix(key)
            .is_some_and(|rest| rest.starts_with([' ', '.', '=']))
    })
}

#[cfg(test)]
mod tests {
    use super::finding;

    #[test]
    fn finding_names_location_rule_fix_and_doc() {
        assert_eq!(
            finding(
                "tools/sample/src/lib.rs:7",
                "single-letter-api",
                "1 above the cap of 0",
                "rename it to say what it holds",
                "docs/development/coding-style.md#code-and-ownership",
            ),
            "tools/sample/src/lib.rs:7 single-letter-api: 1 above the cap of 0. Fix: rename it to \
             say what it holds (docs/development/coding-style.md#code-and-ownership)"
        );
    }
}
