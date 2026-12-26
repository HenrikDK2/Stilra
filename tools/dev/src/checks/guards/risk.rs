//! Every journey declaration names the failure its case catches.

use super::{Source, rust_sources};
use crate::checks::journey_meta;
use crate::common::Result;
use std::collections::BTreeMap;

const MIN_WORDS: usize = 4;

pub fn check() -> Result<Vec<String>> {
    let (problems, count) = risks(rust_sources(&["packages", "libs"])?);
    if problems.is_empty() {
        println!("journey risk ok ({count} cases name their risk)");
    }
    Ok(problems)
}

fn risks<'a>(sources: impl IntoIterator<Item = &'a Source>) -> (Vec<String>, usize) {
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
        let (findings, count) = risks(&[base, test]);
        assert_eq!(count, 2);
        assert_eq!(findings.len(), 1);
        assert!(findings[0].starts_with("packages/package/tests/cases/continue_loading.rs:1:"));
    }
}
