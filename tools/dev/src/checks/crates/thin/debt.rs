//! The working ledger must match the measured graph exactly and may only shrink from Git.
use crate::common::{Result, git, repo};
use std::collections::{BTreeMap, BTreeSet};

const FILE: &str = "tools/scripts/checks/baselines/thin-crates.tsv";

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Debt {
    pub lines: BTreeMap<String, usize>,
    pub edges: BTreeSet<(String, String)>,
}

impl Debt {
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.edges.is_empty()
    }

    pub(super) fn parse(text: &str) -> Result<Self> {
        let mut debt = Self::default();

        for row in text.lines() {
            let fields: Vec<_> = row.split('\t').collect();
            let invalid = || format!("{FILE}: invalid or duplicate row {row:?}");
            let added = match fields.as_slice() {
                ["size", name, count] => {
                    let count = count.parse().map_err(|_| invalid())?;
                    debt.lines.insert((*name).to_owned(), count).is_none()
                }
                ["edge", owner, user] => {
                    debt.edges.insert(((*owner).to_owned(), (*user).to_owned()))
                }
                _ => false,
            };

            if !added {
                return Err(invalid());
            }
        }

        Ok(debt)
    }

    fn growth(&self, allowed: &Self) -> Vec<String> {
        let mut errors = Vec::new();

        for (name, count) in &self.lines {
            let limit = allowed.lines.get(name).copied().unwrap_or(super::LIMIT);
            if *count > limit {
                errors.push(format!(
                    "{name}: {count} src lines (allowed {limit}) with over {} downstream. Extract {name}-api.",
                    super::DOWNSTREAM
                ));
            }
        }

        for (big, user) in self.edges.difference(&allowed.edges) {
            errors.push(format!(
                "{user}: replace the dependency on {big} with {big}-api"
            ));
        }

        errors
    }

    pub(super) fn check(&self, listed: &Self, base: Option<&Self>) -> Result<()> {
        let mut errors = self.growth(listed);
        if let Some(previous) = base {
            errors.extend(listed.growth(previous));
        }

        for (name, limit) in &listed.lines {
            match self.lines.get(name) {
                Some(actual) if actual < limit => {
                    errors.push(format!("{FILE}: reduce {name} to {actual}"))
                }
                None => errors.push(format!("{FILE}: remove resolved size row for {name}")),
                _ => {}
            }
        }

        for (owner, user) in listed.edges.difference(&self.edges) {
            errors.push(format!("{FILE}: remove resolved edge {owner} {user}"));
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }

    pub(super) fn verify(&self) -> Result<()> {
        let text = match std::fs::read_to_string(repo::root().join(FILE)) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(format!("{FILE}: {error}")),
        };
        let listed = Self::parse(&text)?;
        self.check(&listed, None)?;

        for revision in crate::checks::thin_revisions()? {
            if git::output(&["ls-tree", &revision, "--", FILE])?.is_empty() {
                continue;
            }

            let previous = git::output(&["show", &format!("{revision}:{FILE}")])?;
            self.check(&listed, Some(&Self::parse(&previous)?))?;
        }

        Ok(())
    }
}
