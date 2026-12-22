//! Checks that let only reviewed files use something: the files that match a pattern are compared
//! with an allowlist. A new file fails, and so does a listed file that no longer matches.

use super::report::{CONTRACTS, finding, locate_any};
use crate::common::{Result, git, repo};
use std::collections::BTreeSet;

pub(super) struct Allowlist {
    /// Repository path of the list: one source file per line, `#` starts a comment line.
    pub list: &'static str,
    /// Extended regular expression of the guarded use.
    pub pattern: &'static str,
    /// The literal forms of `pattern`, to name the line of a finding.
    pub needles: &'static [&'static str],
    /// Pathspecs that are never searched.
    pub exempt: &'static [&'static str],
    pub rule: &'static str,
    pub problem: &'static str,
    pub fix: &'static str,
    /// What a stale entry stopped doing, as in "no longer reads real time".
    pub stale: &'static str,
}

impl Allowlist {
    pub fn check(&self) -> Result<()> {
        let mut paths = vec!["packages/**/*.rs", "libs/**/*.rs"];
        paths.extend(self.exempt);
        let found = git::files_matching(self.pattern, &paths)?;
        let text = std::fs::read_to_string(repo::root().join(self.list))
            .map_err(|e| format!("{}: {e}", self.list))?;
        let issues = self.issues(&found, &entries(&text));

        if issues.is_empty() {
            return Ok(());
        }

        Err(issues.join("\n"))
    }

    fn issues(&self, found: &BTreeSet<String>, listed: &BTreeSet<String>) -> Vec<String> {
        let unlisted = found.difference(listed).map(|path| {
            finding(
                &locate_any(path, self.needles),
                self.rule,
                self.problem,
                self.fix,
                CONTRACTS,
            )
        });
        let stale = listed
            .difference(found)
            .map(|path| format!("{path}: {}; remove it from {}", self.stale, self.list));

        unlisted.chain(stale).collect()
    }
}

pub(super) fn entries(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests;
