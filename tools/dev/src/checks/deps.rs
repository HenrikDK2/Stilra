//! Fail if a workspace crate depends directly on a non-allowed crate.
//!
//! Every locked third-party crate needs an entry in tools/scripts/checks/baselines/dependency-register.toml.
//! Dependency policy: direct dependencies are workspace crates or wayland-rs crates (name
//! starts with "wayland-").

use crate::common::cargo::{Dependency, Package};
use crate::common::toml::{self, Value};
use crate::common::{Result, cargo, finish, repo};
use std::collections::BTreeSet;
use std::process::ExitCode;

/// Exact-pinned third-party crates a workspace crate may use: (crate, allowed dependencies).
/// RustCrypto for the keyring prompter and Secret Service exchange in stilra-polkit
/// and their test peers. S9 libraries replaced own decoders and shaping after a parity
/// and speed proof (an entry whose library is not kept leaves with its removal).
const EXCEPTIONS: &[(&str, &[&str])] = &[
    (
        "stilra-polkit",
        &["aes", "cbc", "crypto-bigint", "hkdf", "sha2", "zeroize"],
    ),
    (
        "stilra-fakes",
        &["aes", "cbc", "crypto-bigint", "hkdf", "sha2"],
    ),
    ("wm-session", &["flate2"]),
    ("stilra-profile", &["flate2"]),
    ("stilra-image-decode", &["image-webp", "png", "zune-jpeg"]),
    ("stilra-font", &["harfrust"]),
    // Repository tools only (pattern checks); the register lists no other user.
    ("stilra-bench", &["regex-lite"]),
    ("stilra-dev", &["regex-lite"]),
    ("stilra-tool-common", &["regex-lite"]),
];
/// Crates only tests may link: a normal (non-dev) dependency on one is a violation, except
/// between test-only crates (the tier-2 harness binary runs the fakes).
const TEST_ONLY: &[&str] = &["stilra-fakes", "stilra-journey-boot"];

const REGISTER: &str = "tools/scripts/checks/baselines/dependency-register.toml";
const LOCK: &str = "Cargo.lock";
const DEPENDENCY_VERDICTS: &[&str] = &["keep", "replace-with-own"];
const OWN_VERDICTS: &[&str] = &["keep-own", "replace-candidate", "replaced", "undecided"];
const DEPENDENCY_FIELDS: &[&str] = &["reason", "use"];
const OWN_FIELDS: &[&str] = &["reason", "crate", "candidate", "measured"];

fn allowed(package: &Package, dep: &Dependency, members: &BTreeSet<&str>) -> bool {
    let name = dep.name.as_str();

    if TEST_ONLY.contains(&name) && dep.kind != "dev" && !TEST_ONLY.contains(&package.name.as_str())
    {
        return false;
    }

    let fixture =
        package.name == "stilra-image" && dep.kind == "dev" && matches!(name, "image-webp" | "png");
    let registered = EXCEPTIONS
        .iter()
        .any(|(owner, deps)| *owner == package.name && deps.contains(&name));
    let excepted =
        (registered || fixture) && dep.req.starts_with('=') && !dep.uses_default_features;

    members.contains(name) || name.starts_with("wayland-") || excepted
}

fn violations(packages: &[Package]) -> Vec<String> {
    let members: BTreeSet<&str> = packages.iter().map(|p| p.name.as_str()).collect();

    packages
        .iter()
        .flat_map(|package| {
            let members = &members;
            package
                .dependencies
                .iter()
                .filter(move |dep| !allowed(package, dep, members))
                .map(move |dep| format!("{} -> {}", package.name, dep.name))
        })
        .collect()
}

/// Truthy like Python: present and not an empty string.
fn filled(entry: &Value, field: &str) -> bool {
    match entry.get(field) {
        Some(Value::Str(text)) => !text.is_empty(),
        Some(_) => true,
        None => false,
    }
}

fn entry_problems(
    kind: &str,
    entries: &[Value],
    key: &str,
    verdicts: &[&str],
    required: &[&str],
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();

    for entry in entries {
        let name = entry.str_of(key).unwrap_or("?");

        if !seen.insert(name) {
            problems.push(format!("register: duplicate {kind} {name}"));
        }

        for field in required.iter().filter(|field| !filled(entry, field)) {
            problems.push(format!("register: {kind} {name} lacks {field}"));
        }

        if !entry
            .str_of("verdict")
            // perf-ok: small bounded `verdicts`; linear scan beats building an index
            .is_some_and(|verdict| verdicts.contains(&verdict))
        {
            problems.push(format!(
                "register: {kind} {name} verdict must be one of {verdicts:?}"
            ));
        }
    }

    problems
}

fn register_violations(register: &Value, lock: &Value, members: &BTreeSet<&str>) -> Vec<String> {
    let locked: BTreeSet<&str> = lock
        .list("package")
        .iter()
        .filter(|package| package.get("source").is_some())
        .filter_map(|package| package.str_of("name"))
        .collect();
    let entries = register.list("dependency");
    let own = register.list("own");
    let named: BTreeSet<&str> = entries
        .iter()
        .filter_map(|entry| entry.str_of("name"))
        .collect();
    let mut problems: Vec<String> = locked
        .difference(&named)
        .map(|name| format!("{name}: locked third-party crate missing from the register"))
        .collect();
    problems.extend(
        named
            .difference(&locked)
            .map(|name| format!("{name}: register entry for a crate that is not locked")),
    );
    problems.extend(entry_problems(
        "dependency",
        entries,
        "name",
        DEPENDENCY_VERDICTS,
        DEPENDENCY_FIELDS,
    ));
    problems.extend(entry_problems(
        "own area",
        own,
        "area",
        OWN_VERDICTS,
        OWN_FIELDS,
    ));

    for entry in own
        .iter()
        .filter(|e| !e.str_of("crate").is_some_and(|c| members.contains(c)))
    {
        problems.push(format!(
            "register: own area {} names unknown crate {}",
            entry.str_of("area").unwrap_or("?"),
            entry.str_of("crate").unwrap_or("None")
        ));
    }

    problems
}

fn read_toml(path: &str) -> Result<Value> {
    let text =
        std::fs::read_to_string(repo::root().join(path)).map_err(|e| format!("{path}: {e}"))?;

    toml::parse(&text).map_err(|e| format!("{path}: {e}"))
}

pub fn check(packages: &[Package]) -> Result<()> {
    let bad = violations(packages);

    if !bad.is_empty() {
        return Err(format!(
            "disallowed direct dependencies:\n  {}",
            bad.join("\n  ")
        ));
    }

    println!("dependency policy ok ({} workspace crates)", packages.len());
    let members: BTreeSet<&str> = packages.iter().map(|p| p.name.as_str()).collect();
    let bad = register_violations(&read_toml(REGISTER)?, &read_toml(LOCK)?, &members);

    if !bad.is_empty() {
        return Err(format!("dependency register:\n  {}", bad.join("\n  ")));
    }

    println!("dependency register ok ({REGISTER})");

    Ok(())
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(cargo::packages().and_then(|packages| check(&packages)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, deps: &[(&str, &str, &str, bool)]) -> Package {
        Package {
            name: name.into(),
            edition: "2024".into(),
            manifest: format!("/x/{name}/Cargo.toml").into(),
            targets: Vec::new(),
            dependencies: deps
                .iter()
                .map(|(dep, kind, req, defaults)| Dependency {
                    name: (*dep).into(),
                    kind: (*kind).into(),
                    req: (*req).into(),
                    uses_default_features: *defaults,
                })
                .collect(),
        }
    }

    #[test]
    fn only_the_decoder_may_ship_image_libraries() {
        let cases = [
            package(
                "stilra-image-decode",
                &[("png", "normal", "=0.18.1", false)],
            ),
            package("stilra-image", &[("png", "dev", "=0.18.1", false)]),
            package("stilra-image", &[("png", "normal", "=0.18.1", false)]),
            package("stilra-image", &[("zune-jpeg", "dev", "=0.5.15", false)]),
        ];

        assert_eq!(
            violations(&cases),
            ["stilra-image -> png", "stilra-image -> zune-jpeg"]
        );
    }

    #[test]
    fn third_party_and_test_only_edges_are_rejected() {
        let packages = [
            package(
                "app",
                &[
                    ("serde", "normal", "1", true),
                    ("stilra-fakes", "normal", "*", true),
                ],
            ),
            package("stilra-fakes", &[]),
            package("tests", &[("stilra-fakes", "dev", "*", true)]),
            package("stilra-font", &[("harfrust", "normal", "=0.16.2", false)]),
            package("stilra-image", &[("png", "normal", "^0.18", false)]),
        ];

        assert_eq!(
            violations(&packages),
            ["app -> serde", "app -> stilra-fakes", "stilra-image -> png"]
        );
    }
}
