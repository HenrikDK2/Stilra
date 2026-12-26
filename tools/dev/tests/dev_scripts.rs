//! Cloud cache boundary, `dev-guard` and `wait-for` regressions (ports of cloud_cache.sh and
//! dev_guard.sh).

mod cache_integrity;
mod dependency_cache;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use stilra_tool_common::testing::TempDir;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn executable(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// `CARGO_BUILD_BUILD_DIR` after sourcing cloud-env in `dir`, with `settings` exported.
fn build_dir(dir: &Path, settings: &[(&str, &str)]) -> String {
    let mut command = Command::new("bash");
    command
        .args([
            "-c",
            "set -euo pipefail; source tools/scripts/dev/cloud-env; printf '%s' \"${CARGO_BUILD_BUILD_DIR:-}\"",
        ])
        .current_dir(dir)
        .env("STILRA_CLOUD_CACHE", dir.join("cache with spaces"))
        .env("STILRA_CLOUD_TOOLS", dir.join("tools"))
        .env("STILRA_DEV_BIN", env!("CARGO_BIN_EXE_stilra-dev"));

    for name in [
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_BUILD_DIR",
        "WM_COLD_TARGET",
    ] {
        command.env_remove(name);
    }

    let output = command.envs(settings.iter().copied()).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn cloud_cache_tracks_inputs_and_respects_private_builds() {
    let tmp = TempDir::new("cloud-cache");
    let dir = tmp.path();
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::create_dir_all(dir.join("tools/scripts/dev")).unwrap();
    fs::create_dir_all(dir.join("nix")).unwrap();
    fs::create_dir_all(dir.join(".cargo")).unwrap();

    for name in ["cloud-env", "mold-linker", "stilra-dev"] {
        let from = root().join("tools/scripts/dev").join(name);
        fs::copy(from, dir.join("tools/scripts/dev").join(name)).unwrap();
    }

    fs::copy(
        root().join("nix/rust-toolchain.toml"),
        dir.join("nix/rust-toolchain.toml"),
    )
    .unwrap();
    fs::write(dir.join("Cargo.lock"), "").unwrap();
    fs::write(dir.join(".cargo/config.toml"), "").unwrap();
    executable(
        &dir.join("tools/scripts/dev/cloud-packages"),
        "#!/bin/sh\n[ \"$*\" = \"native --check\" ] || touch unexpected-download\nexit 1\n",
    );

    let first = build_dir(dir, &[]);
    let cache = dir.join("cache with spaces");
    assert!(
        first.starts_with(&format!("{}/build-", cache.display())),
        "{first}"
    );

    fs::write(dir.join("source.rs"), "").unwrap();
    assert_eq!(build_dir(dir, &[]), first);

    fs::write(dir.join("Cargo.lock"), "changed\n").unwrap();
    assert_ne!(build_dir(dir, &[]), first);
    assert_eq!(build_dir(dir, &[("CARGO_TARGET_DIR", "private")]), "");
    assert_eq!(build_dir(dir, &[("WM_COLD_TARGET", "1")]), "");
    assert_eq!(
        build_dir(dir, &[("CARGO_BUILD_BUILD_DIR", "custom")]),
        "custom"
    );
    assert!(!dir.join("unexpected-download").exists());
}

fn guard(manifest: &Path, args: &[&str]) -> Output {
    Command::new(root().join("tools/scripts/dev/dev-guard"))
        .args(args)
        // Run the tool under test: the wrapper otherwise builds stilra-dev in the checkout's
        // shared target, replacing the test binaries Cargo has yet to run.
        .env("STILRA_DEV_BIN", env!("CARGO_BIN_EXE_stilra-dev"))
        .current_dir(manifest.parent().unwrap())
        .output()
        .unwrap()
}

fn wait_for(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .arg("wait-for")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn guard_rejects_unknown_packages_and_names_empty_runs() {
    let tmp = TempDir::new("dev-guard");
    let work = tmp.path();
    let workspace = work.join("ws");
    fs::create_dir_all(&workspace).unwrap();
    fs::write(
        workspace.join("Cargo.toml"),
        "[workspace]\nmembers = [\"alpha\", \"beta\"]\nresolver = \"3\"\n",
    )
    .unwrap();

    for name in ["alpha", "beta"] {
        fs::create_dir_all(workspace.join(name).join("src")).unwrap();
        fs::write(
            workspace.join(name).join("Cargo.toml"),
            format!(
                "[package]\nname = \"stilra-{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"
            ),
        )
        .unwrap();
        fs::write(workspace.join(name).join("src/lib.rs"), "").unwrap();
    }

    fs::create_dir_all(workspace.join(".git")).unwrap();
    let _ = Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(&workspace)
        .output();
    let manifest = workspace.join("Cargo.toml");
    let ok = |args: &[&str]| assert!(guard(&manifest, args).status.success(), "{args:?}");
    ok(&[
        "packages",
        "build",
        "-p",
        "stilra-alpha",
        "--package=stilra-beta",
        "-pstilra-alpha",
        "--",
        "-p",
        "nonsense",
    ]);
    ok(&["packages", "test", "--workspace"]);
    ok(&["packages", "build", "-p", "stilra-*"]);

    let bad = guard(&manifest, &["packages", "build", "-p", "stilra-alpa"]);
    assert_eq!(bad.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&bad.stderr)
            .contains("unknown package stilra-alpa; did you mean stilra-alpha")
    );

    let none = work.join("none.log");
    fs::write(&none, "Starting 0 tests across 1 binary\n").unwrap();
    let hint = guard(&manifest, &["zero-tests", none.to_str().unwrap()]);
    assert!(String::from_utf8_lossy(&hint.stderr).contains("composed::tests"));
    let some = work.join("some.log");
    fs::write(&some, "Starting 3 tests across 1 binary\n").unwrap();
    assert!(
        guard(&manifest, &["zero-tests", some.to_str().unwrap()])
            .stderr
            .is_empty()
    );
}

#[test]
fn wait_for_blocks_until_done() {
    let tmp = TempDir::new("dev-wait-for");
    let work = tmp.path();
    // A background job finishes later; an existing file with no pattern returns at once.
    let job = work.join("job.log");
    let writer = {
        let job = job.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            fs::write(&job, "step one\n").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(300));
            fs::write(&job, "step one\njob finished\n").unwrap();
        })
    };
    let job_text = job.to_str().unwrap();
    assert!(wait_for(&[job_text, "job finished", "20"]).status.success());
    writer.join().unwrap();
    assert!(wait_for(&[job_text]).status.success());
    assert_eq!(
        wait_for(&[work.join("missing").to_str().unwrap(), "", "0.1"])
            .status
            .code(),
        Some(124)
    );
    assert_eq!(
        wait_for(&[job_text, "never appears", "0.1"]).status.code(),
        Some(124)
    );
}
