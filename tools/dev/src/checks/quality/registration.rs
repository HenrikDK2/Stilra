//! With Cargo discovery off, a new integration entry must still be compiled.
use crate::common::rustlex::{Kind, lex};
use crate::common::{Result, cargo, repo};
use std::collections::BTreeSet;
use std::path::Path;

fn modules(source: &str) -> BTreeSet<String> {
    let tokens = lex(source);
    let mut found = BTreeSet::new();
    let mut depth = 0usize;
    for triple in tokens.windows(3) {
        match triple[0].value.as_str() {
            "{" | "[" | "(" => depth += 1,
            "}" | "]" | ")" => depth = depth.saturating_sub(1),
            "mod" if depth == 0 && triple[1].kind == Kind::Id && triple[2].value == ";" => {
                found.insert(triple[1].value.clone());
            }
            _ => {}
        }
    }
    found
}

fn missing(directory: &Path, entries: &BTreeSet<String>, source: &str) -> Result<Vec<String>> {
    let linked = modules(source);
    let mut problems = Vec::new();
    for file in std::fs::read_dir(directory).map_err(|e| format!("{}: {e}", directory.display()))? {
        let file = file.map_err(|e| e.to_string())?.path();
        let entry = if file.is_dir() {
            file.join("main.rs")
        } else {
            file
        };

        if !entry.is_file() || entry.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }

        let name = entry
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let path = entry.display().to_string();
        if !entries.contains(&path) && !(entry.parent() == Some(directory) && linked.contains(name))
        {
            problems.push(format!("{path}: unbuilt-test: register the module in tests/all.rs or a [[test]] target in Cargo.toml"));
        }
    }
    Ok(problems)
}

pub(super) fn check(paths: &[String], failures: &mut Vec<String>) -> Result<()> {
    let mut suites = paths
        .iter()
        .filter(|name| name.ends_with("/tests/all.rs"))
        .peekable();
    if suites.peek().is_none() {
        return Ok(());
    }

    let metadata = cargo::metadata()?;
    let entries = metadata
        .get("packages")
        .items()
        .iter()
        .flat_map(|package| package.get("targets").items())
        .filter_map(|target| target.get("src_path").as_str().map(String::from))
        .collect::<BTreeSet<_>>();
    for path in suites {
        let entry = repo::root().join(path);
        if !entries.contains(&entry.display().to_string()) {
            failures.push(format!(
                "{path}: unbuilt-test: register the all test target in Cargo.toml"
            ));
        } else if let Some(directory) = entry.parent() {
            failures.extend(missing(directory, &entries, &super::read(path)?)?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;

    #[test]
    fn registration_ignores_comments_but_keeps_all_named_targets() {
        let dir = TempDir::new("test-entry");
        let probe = dir.write("probe.rs", "");
        dir.write("first.rs", "");
        dir.write("omitted.rs", "");
        dir.write("group/main.rs", "");
        let entries = BTreeSet::from([probe.display().to_string()]);
        let missing = missing(dir.path(), &entries, "mod first; // mod omitted;").unwrap();
        assert_eq!(missing.len(), 2);
        assert!(missing.iter().any(|message| message.contains("omitted.rs")));
        assert!(
            missing
                .iter()
                .any(|message| message.contains("group/main.rs"))
        );
    }
}
