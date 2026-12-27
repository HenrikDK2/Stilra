//! Runtime inputs reported by nextest and by the sandbox that executes its tests.

use super::sandbox_output;
use crate::common::cargo::Package;
use crate::common::json::Json;
use crate::common::sha256::Sha256;
use crate::common::{process, repo};
use crate::ops::cache_files::{EXTERNAL_FIXTURES, RUNTIME_TOOLS, add_external_paths};
use crate::ops::test_cache::{Binary, part};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

pub(super) fn worktree_path(path: &Path) -> PathBuf {
    path.strip_prefix("/workspace")
        .map_or_else(|_| path.to_path_buf(), |inside| repo::root().join(inside))
}

fn under_target(target: &Path, relative: &str) -> Option<PathBuf> {
    let path = Path::new(relative);
    if relative.is_empty()
        || !path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    Some(target.join(path))
}

/// Cargo builds the executables used by integration tests separately from their test binaries.
fn cargo_executables(
    meta: &Json,
    suite: &Json,
    package: &Package,
    target: &Path,
) -> Option<Vec<PathBuf>> {
    let expected: Vec<_> = package
        .targets
        .iter()
        .filter(|target| target.kinds.iter().any(|kind| kind == "bin"))
        .map(|target| &target.name)
        .collect();
    if expected.is_empty() {
        return Some(Vec::new());
    }

    let package_id = suite.get("package-id").as_str()?;
    let platform = suite.get("build-platform").as_str()?;
    let Json::Arr(products) = meta.get("non-test-binaries").get(package_id) else {
        return None;
    };

    let mut by_name = BTreeMap::new();
    for product in products {
        if product.get("kind").as_str()? != "bin-exe"
            || product.get("build-platform").as_str()? != platform
        {
            continue;
        }

        let name = product.get("name").as_str()?;
        let path = under_target(target, product.get("path").as_str()?)?;
        if by_name.insert(name, path).is_some() {
            return None;
        }
    }

    expected
        .into_iter()
        .map(|name| by_name.remove(name.as_str()))
        .collect()
}

pub(super) fn artifacts(
    list: &Json,
    binary: &Binary,
    package: &Package,
    journeys: bool,
    requested: &str,
) -> Option<Vec<PathBuf>> {
    let meta = list.get("rust-build-meta");
    let target = worktree_path(Path::new(meta.get("target-directory").as_str()?));
    if !target.is_absolute() {
        return None;
    }

    // A sole reported profile is no substitute for matching the actual test
    // path. Stale or ambiguous product metadata must force a real run.
    let Json::Arr(outputs) = meta.get("base-output-directories") else {
        return None;
    };

    let profiles = outputs
        .iter()
        .map(|dir| under_target(&target, dir.as_str()?))
        .collect::<Option<Vec<_>>>()?;
    let mut matching = profiles.iter().filter(|dir| binary.path.starts_with(dir));
    let profile = matching.next()?;

    let expected = if requested == "dev" {
        "debug"
    } else {
        requested
    };

    if matching.next().is_some() || profile.file_name()? != expected {
        return None;
    }

    let suite = list.get("rust-suites").get(&binary.id);
    let mut files = if binary.kind == "test" {
        cargo_executables(meta, suite, package, &target)?
    } else {
        Vec::new()
    };

    if files.iter().any(|file| file.parent() != Some(profile)) {
        return None;
    }

    if journeys {
        files.extend(["journey-wm", "stilra-wallpaper"].map(|binary| profile.join(binary)));
        files.extend(
            ["standard-config", "wallpaper.png"]
                .map(|fixture| repo::root().join("tools/fixtures").join(fixture)),
        );
    }

    files.sort_unstable();
    files.dedup();
    Some(files)
}

type Environment<'a> = BTreeMap<&'a str, &'a OsStr>;

fn environment(bytes: &[u8]) -> Option<Environment<'_>> {
    let mut found = BTreeMap::new();
    for record in bytes.strip_suffix(&[0])?.split(|byte| *byte == 0) {
        let split = record.iter().position(|byte| *byte == b'=')?;
        let name = std::str::from_utf8(&record[..split]).ok()?;
        let value = OsStr::from_bytes(&record[split + 1..]);
        if name.is_empty() || found.insert(name, value).is_some() {
            return None;
        }
    }
    Some(found)
}

fn external_inputs(env: &Environment<'_>) -> Vec<PathBuf> {
    let root = repo::root();
    let mut paths: Vec<_> = [
        ".cargo/config.toml",
        ".config/nextest.toml",
        "tools/scripts/dev/sandbox",
        "tools/scripts/dev/stilra-launch",
    ]
    .map(|input| root.join(input))
    .into();
    paths.push(std::env::var_os("STILRA_LAUNCH_BIN").map_or_else(
        || {
            let target = std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| ".target".into());
            root.join(target).join("stilra-host/stilra-launch")
        },
        |path| root.join(path),
    ));
    for name in EXTERNAL_FIXTURES {
        if let Some(value) = env.get(name) {
            paths.extend(std::env::split_paths(value).filter_map(|path| {
                // /usr/share is the sandbox's private directory, not the host's data tree.
                (!path.as_os_str().is_empty() && path != Path::new("/usr/share"))
                    .then(|| root.join(path))
            }));
        }
    }

    if let Some(fonts) = std::env::var_os("JOURNEY_FONTS") {
        paths.push(root.join(fonts));
    }

    if let Some(search) = env.get("PATH") {
        for dir in std::env::split_paths(search) {
            if dir.starts_with("/nix/store") {
                paths.push(dir);
            } else {
                paths.extend(RUNTIME_TOOLS.iter().map(|tool| root.join(&dir).join(tool)));
            }
        }
    }
    paths
}

/// Hash the actual sandbox environment and external inputs together with the list request.
pub(super) fn fingerprint(arguments: &[String], threads: &str) -> Option<String> {
    let captured = sandbox_output(["-0"], Some(threads))?;
    let environment = environment(&captured)?;
    let mut digest = Sha256::default();
    for argument in arguments {
        part(&mut digest, "argument", argument.as_bytes());
    }

    for (name, value) in &environment {
        if !matches!(*name, "_" | "SHLVL") {
            part(&mut digest, name, value.as_bytes());
        }
    }

    part(
        &mut digest,
        "toolchain",
        &process::stdout("rustc", &["-vV"]).ok()?,
    );
    add_external_paths(&mut digest, external_inputs(&environment)).ok()?;
    Some(digest.hex())
}
