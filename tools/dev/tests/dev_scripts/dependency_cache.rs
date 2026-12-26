//! Dependency caching across local worktrees and compiler overrides.

use super::{executable, root};
use std::fs;
use std::process::Command;
use stilra_tool_common::testing::TempDir;

#[test]
fn only_registry_dev_libraries_enter_the_dependency_cache() {
    let tmp = TempDir::new("registry cache");
    let bin = tmp.path();
    executable(&bin.join("rustc"), "#!/bin/sh\necho direct");
    executable(
        &bin.join("sccache"),
        "#!/bin/sh\necho cache:\"$SCCACHE_BASEDIRS\"\nfor arg; do case $arg in linker=*) echo \"$arg\";; esac; done",
    );

    let bash = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("bash"))
        .find(|path| path.is_file())
        .expect("bash on PATH");
    std::os::unix::fs::symlink(bash, bin.join("bash")).unwrap();

    let run = |package: &str, profile: &str, extra: &[&str]| {
        let manifest = bin.join(package);
        let output = Command::new(root().join("tools/scripts/dev/cache-deps"))
            .env_clear()
            .current_dir(bin)
            .env("CARGO_HOME", bin)
            .env("STILRA_CACHE_LINKER", "/stable/mold-linker")
            .env("PATH", bin)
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
