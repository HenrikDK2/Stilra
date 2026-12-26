//! Cloud cache boundary, `dev-guard` and `wait-for` regressions (ports of cloud_cache.sh and
//! dev_guard.sh).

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

#[test]
fn only_registry_dev_libraries_enter_the_dependency_cache() {
    let tmp = TempDir::new("registry cache");
    let bin = tmp.path();
    executable(&bin.join("rustc"), "#!/bin/sh\necho direct");
    executable(
        &bin.join("sccache"),
        "#!/bin/sh\necho cache:\"$SCCACHE_BASEDIRS\"\nfor arg; do case $arg in linker=*) echo \"$arg\";; esac; done",
    );

    let run = |package: &str, profile: &str, extra: &[&str]| {
        let manifest = bin.join(package);
        let output = Command::new(root().join("tools/scripts/dev/cache-deps"))
            .env_clear()
            .current_dir(bin)
            .env("CARGO_HOME", bin)
            .env("STILRA_CACHE_LINKER", "/stable/mold-linker")
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("CARGO_MANIFEST_DIR", &manifest)
            .arg(bin.join("rustc"))
            .args(["--crate-type", "lib", "--out-dir"])
            .arg(bin.join(profile).join("build/name/123/out"))
            .arg(manifest.join("src/lib.rs"))
            .args(extra)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };

    let registry = "registry/src/id/pkg";
    assert_eq!(
        run(registry, "debug", &[]),
        format!("cache:{}\n", root().display())
    );
    assert_eq!(run("local", "debug", &[]), "direct\n");
    assert_eq!(run(registry, "release", &[]), "direct\n");
    let local = format!("linker={}/tools/scripts/dev/mold-linker", root().display());
    assert!(run(registry, "debug", &["-C", &local]).ends_with("linker=/stable/mold-linker\n"));
    let custom = ["-C", "linker=/custom/linker"];
    assert!(run(registry, "debug", &custom).ends_with("linker=/custom/linker\n"));

    for args in [
        &["--test"][..],
        &["@flags"],
        &["-C", "incremental=local"],
        &["-Cincremental=local"],
        &["--crate-type", "proc-macro"],
        &["--extern", "derive=/tmp/libderive.so"],
        &["--crate-name", "build_script_build"],
    ] {
        assert_eq!(run(registry, "debug", args), "direct\n", "{args:?}");
    }
}

#[test]
fn local_cargo_defaults_to_dependency_cache_only_without_overrides() {
    let tmp = TempDir::new("local cache");
    let repo = tmp.path();
    for dir in [".git", "tools/devtools", "tools/scripts/dev"] {
        fs::create_dir_all(repo.join(dir)).unwrap();
    }
    for file in ["tools/devtools/dev-env", "tools/scripts/dev/cache-deps"] {
        fs::copy(root().join(file), repo.join(file)).unwrap();
    }
    executable(
        &repo.join("cargo"),
        r#"#!/bin/sh
if [ "$1" = -Zunstable-options ]; then
    echo "$BUILD_CONFIG"
else
    echo "${RUSTC_WRAPPER-unset}"
fi"#,
    );
    executable(&repo.join("sccache"), "#!/bin/sh\nexit 1");
    for bash in [false, true] {
        let run = |settings: &[(&str, &str)], args: &[&str]| {
            let mut cmd = if bash {
                Command::new(repo.join("tools/devtools/dev-env"))
            } else {
                let mut cmd = Command::new(env!("CARGO_BIN_EXE_stilra-dev"));
                cmd.arg("dev");
                cmd
            };
            let out = cmd
                .arg("cargo")
                .args(args)
                .current_dir(repo)
                .env_clear()
                .env("STILRA_DEV_ENV", "1")
                .env("STILRA_CACHE_LINKER", "/stable/mold-linker")
                .env("BUILD_CONFIG", r#"{"build":{}}"#)
                .env(
                    "PATH",
                    format!("{}:{}", repo.display(), std::env::var("PATH").unwrap()),
                )
                .envs(settings.iter().copied())
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        assert!(run(&[], &[]).ends_with("/tools/scripts/dev/cache-deps\n"));
        assert_eq!(run(&[("STILRA_SCCACHE", "0")], &[]), "unset\n");
        assert_eq!(run(&[("CI", "true")], &[]), "unset\n");
        assert_eq!(run(&[("RUSTC_WRAPPER", "")], &[]), "\n");
        assert_eq!(run(&[("RUSTC", "custom")], &[]), "unset\n");
        let custom = r#"{"build":{"rustc-wrapper":"/custom/wrapper"}}"#;
        assert_eq!(run(&[("BUILD_CONFIG", custom)], &[]), "unset\n");
        assert_eq!(run(&[], &["--config", "my.toml"]), "unset\n");
        assert_eq!(run(&[], &["build", "--config=my.toml"]), "unset\n");
    }
}

#[test]
fn dependency_mode_preserves_incremental_and_caller_wrappers() {
    let tmp = TempDir::new("shared-cache");
    executable(&tmp.path().join("sccache"), "#!/bin/sh\nexit 1");
    let settings = |override_name: Option<&str>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_stilra-dev"));
        cmd.args(["shared-cache", "--exports"])
            .current_dir(root())
            .env_clear()
            .env("STILRA_SCCACHE", "deps")
            .env("PATH", tmp.path());
        if let Some(name) = override_name {
            cmd.env(name, "custom");
        }

        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };

    let shared = settings(None);
    assert!(shared.contains("tools/scripts/dev/cache-deps"), "{shared}");
    assert!(!shared.contains("CARGO_INCREMENTAL"), "{shared}");
    for name in [
        "RUSTC_WRAPPER",
        "CARGO_BUILD_RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
    ] {
        assert!(!settings(Some(name)).contains("RUSTC_WRAPPER"), "{name}");
    }
}
