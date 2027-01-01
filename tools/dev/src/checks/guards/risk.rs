//! Every journey declaration names the failure its case catches, and source paths that exist:
//! a case is picked for a change by path, so a moved source would silently drop it.

use super::{Source, rust_sources};
use crate::checks::journey_meta;
use crate::common::{Result, repo};
use std::collections::BTreeMap;

const MIN_WORDS: usize = 4;

pub fn check() -> Result<Vec<String>> {
    let root = repo::root();
    let sources = rust_sources(&["packages", "libs"])?;
    let (problems, count) = risks(sources, |path| root.join(path).exists());

    if problems.is_empty() {
        println!("journey risk ok ({count} cases name their risk and existing paths)");
    }

    Ok(problems)
}

fn risks<'a>(
    sources: impl IntoIterator<Item = &'a Source>,
    exists: impl Fn(&str) -> bool,
) -> (Vec<String>, usize) {
    let mut packages: BTreeMap<&str, Vec<(&str, journey_meta::Case)>> = BTreeMap::new();
    for (name, text) in sources {
        let Some((package, _)) = name.split_once("/tests/") else {
            continue;
        };

        packages.entry(package).or_default().extend(
            journey_meta::cases(text)
                .into_iter()
                .map(|case| (name.as_str(), case)),
        );
    }

    let mut problems = Vec::new();
    let mut count = 0;
    for definitions in packages.values() {
        for (file, case) in definitions {
            let lookup = |key: &str| {
                definitions
                    .iter()
                    .find(|(owner, case)| owner == file && case.constant() == key)
                    .or_else(|| {
                        let mut candidates = definitions
                            .iter()
                            .filter(|(_, case)| case.constant() == key);
                        let first = candidates.next()?;
                        candidates.next().is_none().then_some(first)
                    })
                    .map(|(_, case)| case)
            };
            count += 1;
            if case
                .risk(lookup)
                .is_none_or(|risk| risk.split_whitespace().count() < MIN_WORDS)
            {
                problems.push(format!(
                    "{file}:{}: risk must be a sentence naming the failure the case catches",
                    case.line
                ));
            }

            for path in case.paths(lookup).unwrap_or_default() {
                if !exists(path) {
                    problems.push(format!(
                        "{file}:{}: journey path {path} does not exist",
                        case.line
                    ));
                }
            }
        }
    }
    (problems, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grouped_journey_can_use_the_parent_modules_import() {
        let base = (
            "packages/package/tests/cases/main.rs".into(),
            "use stilra_journey::Meta; const BASE: Meta = Meta { risk: \"A default failure description\", ..Meta::DEFAULT };".into(),
        );
        let test = (
            "packages/package/tests/cases/continue_loading.rs".into(),
            "use super::Meta; const CASE: Meta = Meta { name: \"keeps_loading\", risk: \"short\", ..BASE };".into(),
        );
        let (findings, count) = risks(&[base, test], |_| true);
        assert_eq!(count, 2);
        assert_eq!(findings.len(), 1);
        assert!(findings[0].starts_with("packages/package/tests/cases/continue_loading.rs:1:"));
    }

    #[test]
    fn a_journey_path_that_names_nothing_fails() {
        let case = (
            "packages/package/tests/a.rs".into(),
            "use stilra_journey::Meta; const CASE: Meta = Meta { risk: \"A default failure description\", paths: &[\"here\", \"gone\"], ..Meta::DEFAULT };".into(),
        );
        let (findings, _) = risks(&[case], |path| path == "here");

        assert_eq!(
            findings,
            ["packages/package/tests/a.rs:1: journey path gone does not exist"]
        );
    }
}
