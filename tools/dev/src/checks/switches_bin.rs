//! Binary side of check-test-switches: scan built binaries for switch names, build the
//! nix-shipped crates the way nix does.

use crate::common::{Result, cargo, repo};
use std::collections::BTreeSet;
use std::path::PathBuf;

pub const FIXED: &[&str] = &[
    "STILRA_VCLOCK",
    "STILRA_TEST_CONTROL_SECRET",
    "STILRA_OPT_VERIFY",
    "STILRA_OPT",
];
pub const PREFIX: &str = "WM_TEST_";

pub fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_'
}

/// Unterminated rodata runs `WM_TEST_A` into its neighbour: report the known name.
fn known_prefix(found: &str, names: &BTreeSet<String>) -> String {
    names
        .iter()
        .filter(|name| found.starts_with(name.as_str()))
        .max_by_key(|name| name.len())
        .cloned()
        .unwrap_or_else(|| found.to_string())
}

/// Leftmost match at `at`: a known name (longest first), then the always-present patterns.
fn match_at(data: &[u8], at: usize, names: &[&str]) -> usize {
    let rest = &data[at..];

    if let Some(name) = names.iter().find(|name| rest.starts_with(name.as_bytes())) {
        return name.len();
    }

    if rest.starts_with(PREFIX.as_bytes()) {
        let run = rest[PREFIX.len()..]
            .iter()
            .take_while(|b| is_name_byte(**b))
            .count();

        if run > 0 {
            return PREFIX.len() + run;
        }
    }

    FIXED
        .iter()
        .find(|name| rest.starts_with(name.as_bytes()))
        .map_or(0, |name| name.len())
}

pub fn scan_bytes(data: &[u8], names: &BTreeSet<String>) -> BTreeSet<String> {
    let mut by_length: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut found = BTreeSet::new();
    let mut at = 0;

    by_length.sort_by_key(|name| std::cmp::Reverse(name.len()));

    while at < data.len() {
        if !data[at].is_ascii_uppercase() {
            at += 1;
            continue;
        }

        let length = match_at(data, at, &by_length);

        if length == 0 {
            at += 1;
        } else {
            found.insert(known_prefix(
                &String::from_utf8_lossy(&data[at..at + length]),
                names,
            ));
            at += length;
        }
    }

    found
}

/// Switch names present in the binaries (any byte context, like `strings | grep`).
pub fn binary_problems(binaries: &[(String, Vec<u8>)], names: &BTreeSet<String>) -> Vec<String> {
    binaries
        .iter()
        .filter_map(|(label, data)| {
            let found = scan_bytes(data, names);

            (!found.is_empty()).then(|| {
                format!(
                    "{label}: test switches {}",
                    found.into_iter().collect::<Vec<_>>().join(", ")
                )
            })
        })
        .collect()
}

/// Build `crates` like nix does (release, no features) and return their binaries.
pub fn release_binaries(crates: &BTreeSet<String>) -> Result<Vec<PathBuf>> {
    let packages = cargo::packages()?;
    let missing: Vec<_> = crates
        .iter()
        .filter(|name| !packages.iter().any(|package| &package.name == *name))
        .collect();
    if crates.is_empty() || !missing.is_empty() {
        return Err(format!(
            "invalid shipped crate selection, missing {missing:?}"
        ));
    }

    let target = repo::root().join(".target/rel");
    let mut command = std::process::Command::new("cargo");

    command.args(["build", "--quiet", "--release", "--locked"]);
    command.env("CARGO_RESOLVER_FEATURE_UNIFICATION", "package");

    for krate in crates {
        command.args(["-p", krate]);
    }

    let status = command
        .env("CARGO_TARGET_DIR", &target)
        .env("STILRA_BUILD_COMMIT", "check")
        .current_dir(repo::root())
        .status()
        .map_err(|e| format!("cargo build: {e}"))?;

    if !status.success() {
        return Err("cargo build --release failed".to_string());
    }

    let binaries: Vec<_> = packages
        .iter()
        .filter(|package| crates.contains(&package.name))
        .flat_map(|package| {
            package
                .targets
                .iter()
                .filter(|t| t.kinds.iter().any(|k| k == "bin"))
        })
        .map(|target_info| target.join("release").join(&target_info.name))
        .collect();
    if binaries.is_empty() {
        return Err("shipped crate selection contains no binaries".into());
    }
    Ok(binaries)
}

#[cfg(test)]
mod tests {
    use super::scan_bytes;
    use std::collections::BTreeSet;

    #[test]
    fn unterminated_rodata_reports_the_known_name() {
        let names: BTreeSet<String> = ["WM_TEST_PLANTED".to_string()].into();
        let found = scan_bytes(b"\0WM_TEST_PLANTEDSTILRA_LOG\0", &names);

        assert_eq!(found.into_iter().collect::<Vec<_>>(), ["WM_TEST_PLANTED"]);
    }
}
