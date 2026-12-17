//! The reviewed smoke cases, their journey owners in the cargo metadata and the strict verdict.

use crate::common::{Result, json::Json};
use regex_lite::Regex;
use std::collections::BTreeMap;

pub const CASES: [&str; 17] = [
    "osd_volume",
    "panel_notice_card",
    "notification_actions",
    "notification_actions_scale_2",
    "greeter_choices",
    "polkit_dialog",
    "keyring_prompt",
    "network_secrets",
    "seek_open",
    "picker_modes",
    "file_chooser_modes",
    "file_ops",
    "viewer_slide",
    "files_frost",
    "capture_editor",
    "task_manager_priority",
    "task_manager_performance",
];

/// One case with the package and journey test target that own it.
pub type Row = (String, String, String);

/// Source names narrow compilation. Only the compiled catalog authorizes a case.
pub fn resolve(metadata: &Json, cases: &[&str]) -> Result<Vec<Row>> {
    let function = Regex::new(r"\bfn\s+(\w+)\s*\(").expect("static pattern");
    let mut owners: BTreeMap<&str, (String, String)> = BTreeMap::new();
    let known: std::collections::HashMap<&str, &str> = cases.iter().map(|c| (*c, *c)).collect();

    for package in metadata.get("packages").items() {
        for target in package.get("targets").items() {
            let name = target.get("name").as_str().unwrap_or_default();
            let is_test = target
                .get("kind")
                .items()
                .iter()
                .any(|k| k.as_str() == Some("test"));

            if !is_test || !name.starts_with("journey_") {
                continue;
            }

            let src = target.get("src_path").as_str().unwrap_or_default();
            let text = std::fs::read_to_string(src).map_err(|e| format!("{src}: {e}"))?;

            for found in function.captures_iter(&text) {
                let Some(&case) = known.get(&found[1]) else {
                    continue;
                };
                let owner = (
                    package.get("name").as_str().unwrap_or_default().to_owned(),
                    name.to_owned(),
                );

                if owners.insert(case, owner).is_some() {
                    return Err(format!("ambiguous journey: {case}"));
                }
            }
        }
    }

    let mut missing: Vec<&str> = cases
        .iter()
        .copied()
        .filter(|c| !owners.contains_key(c))
        .collect();
    missing.sort_unstable();
    let unique: std::collections::BTreeSet<&&str> = cases.iter().collect();

    if !missing.is_empty() || unique.len() != cases.len() {
        let shown: Vec<String> = missing.iter().map(|m| format!("'{m}'")).collect();

        return Err(format!(
            "duplicate smoke IDs or missing journeys: [{}]",
            shown.join(", ")
        ));
    }

    Ok(cases
        .iter()
        .map(|c| {
            let (package, target) = owners[c].clone();
            ((*c).to_owned(), package, target)
        })
        .collect())
}

/// Whether the compiled catalog lists `name` exactly once and runnable outside the full suite.
pub fn authorized(catalog: &[Json], name: &str) -> bool {
    let mut matches = catalog
        .iter()
        .filter(|meta| meta.get("name").as_str() == Some(name));

    match (matches.next(), matches.next()) {
        (Some(meta), None) => meta.get("full_suite_only").as_bool() == Some(false),
        _ => false,
    }
}

/// Exit zero, no skip wording, and exactly one `1 passed` summary.
pub fn passed(code: i32, output: &str) -> bool {
    let summary = "test result: ok. 1 passed; 0 failed; 0 ignored;";
    let skip = Regex::new(r"(?i)\b(?:skip|skipped|skipping)\b").expect("static pattern");

    code == 0 && !skip.is_match(output) && output.matches(summary).count() == 1
}
