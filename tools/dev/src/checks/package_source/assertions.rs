//! Identity assertions over the Nix component source evaluation.

use super::timing::PACKAGES;
use crate::common::Result;
use crate::common::json::Json;
use std::collections::BTreeSet;
use std::path::Path;

type Names = BTreeSet<String>;

/// Cases whose evaluation must fail. A stale audited hash must never broaden the source.
pub const EXPECTED_FAILURES: &[&str] = &[
    "unsupported-glob",
    "unresolved-dependency",
    "missing-member-manifest",
    "missing-target-source",
    "lockfile",
    "lock-dependency",
    "lock-dependency-resource",
    "build-script",
    "shader-macro",
];
const STALE_HASH: &[&str] = &[
    "lockfile",
    "lock-dependency",
    "lock-dependency-resource",
    "build-script",
    "shader-macro",
];
const LEXICAL: &[&str] = &[
    "commented-include",
    "braced-include",
    "bracketed-include",
    "aliased-include",
    "commented-generic-alias",
    "commented-path",
    "conditional-path",
    "inner-path",
    "lexical-resource-edit",
];

fn set(items: &[&str]) -> Names {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn packages<'a>(results: &'a Json, case: &str) -> &'a Json {
    results.get(case).get("value").get("packages")
}

/// Components whose `key` differs between the baseline and the candidate must equal the expectation.
fn assert_changes(baseline: &Json, candidate: &Json, expected: [&Names; 3]) -> Result<()> {
    for (key, expected) in ["source", "derivation", "stamped"]
        .into_iter()
        .zip(expected)
    {
        let actual: Names = baseline
            .fields()
            .iter()
            .filter(|(name, package)| package.get(key) != candidate.get(name).get(key))
            .map(|(name, _)| name.clone())
            .collect();

        if &actual != expected {
            return Err(format!("{key}: changed {actual:?}, expected {expected:?}"));
        }
    }

    Ok(())
}

fn unfiltered(results: &Json, case: &str, name: &str) -> bool {
    packages(results, case)
        .get(name)
        .get("scope")
        .get("filtered")
        .as_bool()
        != Some(true)
}

fn source_changes(results: &Json, baseline: &Json, all: &Names) -> Result<()> {
    // Std-only tools: neither depends on `libs/platform/sys`, so a change there skips them.
    let mut shared = all.clone();
    shared.remove("stilra-vmtest");
    shared.remove("stilra-zerotier-import");
    let table: [(&str, Names); 11] = [
        ("worktree", set(&[])),
        ("leaf", set(&["files"])),
        ("shared", shared),
        ("profile", all.clone()),
        ("development-config", set(&[])),
        // The protocol XML reaches every component through `stilra-wlclient`'s client bindings.
        (
            "resource",
            set(&[
                "compositor",
                "files",
                "greeter",
                "image-viewer",
                "lock",
                "notifications",
                "osd",
                "panel",
                "polkit",
                "portal",
                "screenshot",
                "stilra-seek",
                "stilra-task-manager",
                "wallpaper",
            ]),
        ),
        ("install-data", set(&["files"])),
        ("dependency", all.clone()),
        ("dynamic-include", set(&["files"])),
        ("external-target", all.clone()),
        ("symlink", all.clone()),
    ];

    for (name, sources) in table {
        assert_changes(
            baseline,
            packages(results, name),
            [&sources, &sources, &sources],
        )?;
        println!(
            "source identity: {name}: {}/{} components changed",
            sources.len(),
            all.len()
        );
    }

    for name in STALE_HASH {
        if results.get(name).get("success").as_bool() != Some(false) {
            return Err(format!("stale audited hash did not fail: {name}"));
        }
    }

    Ok(())
}

fn lexical_changes(results: &Json, baseline: &Json) -> Result<()> {
    let both = set(&["files", "panel"]);

    for name in LEXICAL {
        let candidate = packages(results, name);
        assert_changes(baseline, candidate, [&both, &both, &both])?;

        if !unfiltered(results, name, "files") {
            return Err(format!("{name}: files stayed filtered"));
        }

        let resource = if *name == "inner-path" {
            "source_fixture.rs"
        } else {
            "source-fixture.txt"
        };
        let source = candidate.get("files").get("source").as_str().unwrap_or("");

        if !Path::new(source)
            .join("packages/stilra-panel/main/data")
            .join(resource)
            .is_file()
        {
            return Err(format!("{name}: resource missing from the files source"));
        }
    }

    let (first, second) = (
        packages(results, "commented-include"),
        packages(results, "lexical-resource-edit"),
    );

    assert_changes(first, second, [&both, &both, &both])
}

fn stamping(results: &Json, baseline: &Json, all: &Names) -> Result<()> {
    let none = set(&[]);

    for name in ["compiler", "flags", "release-a"] {
        assert_changes(baseline, packages(results, name), [&none, all, all])?;
    }

    // A revision changes only the stamp step; compilation identity stays shared.
    assert_changes(baseline, packages(results, "revision"), [&none, &none, all])?;

    assert_changes(
        packages(results, "release-a"),
        packages(results, "release-b"),
        [&none, &none, all],
    )
}

pub fn check_identities(results: &Json) -> Result<()> {
    for (name, result) in results.fields() {
        if result.get("success").as_bool() != Some(!EXPECTED_FAILURES.contains(&name.as_str())) {
            return Err(format!("unexpected evaluation result: {name}"));
        }
    }

    let baseline = packages(results, "baseline");
    let all: Names = baseline
        .fields()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    let expected = set(PACKAGES);

    if all != expected {
        let diff: Vec<_> = all.symmetric_difference(&expected).collect();
        return Err(format!("component inventory changed: {diff:?}"));
    }

    if baseline
        .fields()
        .iter()
        .any(|(_, package)| package.get("scope").get("filtered").as_bool() != Some(true))
    {
        return Err("baseline components must be filtered".into());
    }

    source_changes(results, baseline, &all)?;
    lexical_changes(results, baseline)?;
    stamping(results, baseline, &all)?;
    let selected = packages(results, "dependency")
        .get("files")
        .get("scope")
        .get("selected");

    if !selected
        .items()
        .iter()
        .any(|item| item.as_str() == Some("tools/common"))
    {
        return Err("dependency: tools/common is not selected for files".into());
    }

    for (case, names) in [
        ("dynamic-include", set(&["files"])),
        ("external-target", all.clone()),
        ("symlink", all),
    ] {
        if names.iter().any(|name| !unfiltered(results, case, name)) {
            return Err(format!("{case}: components stayed filtered"));
        }
    }

    println!(
        "source identity: compiler, flags, revision-only stamping, release stamping \
         and conservative failures passed"
    );

    Ok(())
}
