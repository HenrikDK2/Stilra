//! Every entry in the performance technique register (tools/perf/techniques.toml) names its
//! technique, source, date, versions, outcome status and opt! switch, so later captures can reuse
//! it. The register is a small TOML subset: `[[technique]]` tables of `key = "value"` lines.

use crate::common::repo;
use std::collections::BTreeMap;

const REGISTER: &str = "tools/perf/techniques.toml";
const REQUIRED: &[&str] = &[
    "technique",
    "source",
    "date",
    "versions",
    "status",
    "switch",
];
const STATUSES: &[&str] = &["accepted", "rejected", "untested"];

/// One `[[technique]]` table: its header line and its key/value pairs.
struct Entry {
    line: usize,
    keys: BTreeMap<String, String>,
}

fn entries_in(text: &str) -> std::result::Result<Vec<Entry>, String> {
    let mut entries: Vec<Entry> = Vec::new();

    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let number = index + 1;

        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[technique]]" {
            entries.push(Entry {
                line: number,
                keys: BTreeMap::new(),
            });
            continue;
        }

        let bad = || format!("{REGISTER}:{number}: expected [[technique]] or key = \"value\"");
        let (key, value) = line.split_once('=').ok_or_else(bad)?;
        let value = value.trim();
        let quoted = value.len() >= 2 && value.starts_with('"') && value.ends_with('"');
        let entry = entries
            .last_mut()
            .ok_or_else(|| format!("{REGISTER}:{number}: key before the first [[technique]]"))?;

        if !quoted {
            return Err(format!(
                "{REGISTER}:{number}: value of {key} must be quoted"
            ));
        }

        let key = key.trim();
        let value = value[1..value.len() - 1].to_owned();
        if entry.keys.insert(key.to_owned(), value).is_some() {
            return Err(format!("{REGISTER}:{number}: duplicate key {key}"));
        }
    }

    Ok(entries)
}

/// Problems in the register text: unparsable lines, and each entry missing a required key,
/// with an empty value or with a status outside the outcome list.
pub fn problems_in(text: &str) -> Vec<String> {
    let entries = match entries_in(text) {
        Ok(entries) => entries,
        Err(problem) => return vec![problem],
    };
    let mut problems = Vec::new();

    for entry in &entries {
        let value = |name: &str| entry.keys.get(name).map(|value| value.trim());

        for name in REQUIRED {
            if value(name).is_none_or(str::is_empty) {
                problems.push(format!(
                    "{REGISTER}:{}: entry lacks {name} (technique, source, date, versions, status, switch)",
                    entry.line
                ));
            }
        }

        if let Some(status) = value("status").filter(|s| !s.is_empty())
            && !STATUSES.contains(&status)
        {
            problems.push(format!(
                "{REGISTER}:{}: status {status:?} is not one of accepted, rejected, untested",
                entry.line
            ));
        }
    }

    problems
}

/// Problems in the register file on disk. A missing file is skipped like docs_unfree does,
/// because the docs path check already rejects workflow references to a missing register.
pub fn problems() -> Vec<String> {
    match std::fs::read_to_string(repo::root().join(REGISTER)) {
        Ok(text) => problems_in(&text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => vec![format!(
            "{REGISTER}: cannot read technique register: {error}"
        )],
    }
}

#[cfg(test)]
mod tests {
    use super::problems_in;

    const ENTRY: &str = concat!(
        "[[technique]]\n",
        "technique = \"batched wakeups\"\n",
        "source = \"https://example.org/post\"\n",
        "date = \"2026-12-01\"\n",
        "versions = \"mesa 25.2\"\n",
        "status = \"untested\"\n",
        "switch = \"none\"\n",
    );

    #[test]
    fn header_only_register_is_valid() {
        assert!(problems_in("# header only\n\n").is_empty());
    }

    #[test]
    fn complete_entry_is_valid() {
        assert!(problems_in(ENTRY).is_empty(), "{:?}", problems_in(ENTRY));
    }

    #[test]
    fn repeated_key_cannot_supply_a_valid_technique() {
        let problems = problems_in(&format!("{ENTRY}status = \"accepted\"\n"));
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("duplicate key"))
        );
    }

    #[test]
    fn each_missing_key_is_named() {
        for key in [
            "technique",
            "source",
            "date",
            "versions",
            "status",
            "switch",
        ] {
            let mut text = String::new();
            for line in ENTRY.lines().filter(|line| !line.starts_with(key)) {
                text.push_str(line);
                text.push('\n');
            }
            let problems = problems_in(&text);
            assert_eq!(problems.len(), 1, "{key}: {problems:?}");
            assert!(
                problems[0].contains(&format!("lacks {key}")),
                "{problems:?}"
            );
        }
    }

    #[test]
    fn empty_value_counts_as_missing() {
        let problems = problems_in(&ENTRY.replace("switch = \"none\"", "switch = \"\""));
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("lacks switch"));
    }

    #[test]
    fn unknown_status_is_rejected() {
        let problems = problems_in(&ENTRY.replace("untested", "maybe"));
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("not one of"));
    }

    #[test]
    fn unquoted_value_and_orphan_key_are_rejected() {
        let unquoted = problems_in(&ENTRY.replace("\"mesa 25.2\"", "mesa"));
        assert!(unquoted[0].contains("must be quoted"), "{unquoted:?}");

        let orphan = problems_in("technique = \"x\"\n");
        assert!(orphan[0].contains("before the first"), "{orphan:?}");
    }
}
