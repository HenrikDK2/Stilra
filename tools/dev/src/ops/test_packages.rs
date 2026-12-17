//! Package metadata (cached) and crate-name resolution for `test-crates`.

use crate::common::cargo::Package;
use crate::common::repo;
use std::collections::{BTreeMap, BTreeSet};

pub use crate::common::cargo::packages;

fn aliases(package: &Package) -> Vec<String> {
    let directory = package
        .directory()
        .strip_prefix(repo::root())
        .unwrap_or(package.directory());
    let short = package
        .name
        .strip_prefix("stilra-")
        .unwrap_or(&package.name);
    let base = directory
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().to_string());

    vec![
        package.name.clone(),
        short.to_string(),
        directory.display().to_string(),
        base,
    ]
}

/// difflib-style similarity ratio (Ratcliff/Obershelp).
pub fn ratio(left: &[char], right: &[char]) -> f64 {
    fn matches(left: &[char], right: &[char]) -> usize {
        let (mut best, mut at_left, mut at_right) = (0, 0, 0);

        for i in 0..left.len() {
            for j in 0..right.len() {
                let mut k = 0;

                while i + k < left.len() && j + k < right.len() && left[i + k] == right[j + k] {
                    k += 1;
                }

                if k > best {
                    (best, at_left, at_right) = (k, i, j);
                }
            }
        }

        if best == 0 {
            return 0;
        }

        best + matches(&left[..at_left], &right[..at_right])
            + matches(&left[at_left + best..], &right[at_right + best..])
    }

    if left.is_empty() && right.is_empty() {
        return 1.0;
    }

    2.0 * matches(left, right) as f64 / (left.len() + right.len()) as f64
}

type Resolved = (Vec<String>, Vec<String>);

/// Map user spellings to package names; (resolved, errors).
pub fn resolve(names: &[String], packages: &[Package]) -> Resolved {
    let mut table: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for package in packages {
        for alias in aliases(package) {
            table.entry(alias).or_default().insert(package.name.clone());
        }
    }

    let (mut resolved, mut errors) = (Vec::new(), Vec::new());

    for raw in names {
        let key = raw.trim().trim_end_matches('/');
        let key = key.strip_prefix("./").unwrap_or(key);
        let exact: BTreeSet<String> = packages
            .iter()
            .filter(|p| p.name == key)
            .map(|p| p.name.clone())
            .collect();
        let found = if exact.is_empty() {
            table.get(key).cloned().unwrap_or_default()
        } else {
            exact
        };

        if found.len() == 1 {
            resolved.extend(found);
        } else if !found.is_empty() {
            let list: Vec<&str> = found.iter().map(String::as_str).collect();
            errors.push(format!("{raw}: ambiguous, use one of {}", list.join(", ")));
        } else {
            let chars: Vec<char> = key.chars().collect();
            let mut scored: Vec<(f64, &String)> = table
                .keys()
                .map(|alias| (ratio(&chars, &alias.chars().collect::<Vec<_>>()), alias))
                .filter(|(score, _)| *score >= 0.5)
                .collect();
            scored.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(a.1)));
            let near: BTreeSet<&String> = scored
                .iter()
                .take(4)
                .flat_map(|(_, alias)| table[*alias].iter())
                .collect();
            let hint = if near.is_empty() {
                String::new()
            } else {
                let list: Vec<&str> = near.iter().map(|s| s.as_str()).collect();
                format!("; nearest: {}", list.join(", "))
            };
            errors.push(format!("{raw}: unknown crate{hint}"));
        }
    }

    (resolved, errors)
}

#[cfg(test)]
mod tests {
    use super::ratio;

    #[test]
    fn similarity_orders_near_names() {
        let chars = |text: &str| text.chars().collect::<Vec<char>>();

        assert!(ratio(&chars("wlclien"), &chars("wlclient")) > 0.9);
        assert!(ratio(&chars("wlclien"), &chars("panel")) < 0.5);
    }
}
