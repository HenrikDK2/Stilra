//! Only select individual binaries when Cargo confirms every edited file is a test root.
use super::{Names, repo, scope};
use crate::common::cargo;
use std::path::Path;

pub(super) fn integration(
    changes: &Names,
    owners: &Names,
    refs: &scope::References,
) -> Vec<String> {
    if owners.len() != 1
        || changes
            .iter()
            .any(|file| !file.contains("/tests/") || refs.contains_key(file))
    {
        return Vec::new();
    }

    let Ok(data) = cargo::metadata() else {
        return Vec::new();
    };

    let mut pending = changes.clone();
    let mut tests = Vec::new();
    for package in data.get("packages").items() {
        let Some(name) = package.get("name").as_str() else {
            continue;
        };
        if !owners.contains(name) {
            continue;
        }

        for target in package.get("targets").items() {
            if !target
                .get("kind")
                .items()
                .iter()
                .any(|kind| kind.as_str() == Some("test"))
            {
                continue;
            }

            let Some(name) = target.get("name").as_str() else {
                continue;
            };
            let Some(src) = target.get("src_path").as_str().map(Path::new) else {
                continue;
            };
            let Some(path) = src.strip_prefix(repo::root()).ok().and_then(Path::to_str) else {
                continue;
            };

            if changes.contains(path) && src.is_file() {
                pending.remove(path);
                tests.push(format!("--test={name}"));
            }
        }
    }

    if pending.is_empty() {
        tests
    } else {
        Vec::new()
    }
}
