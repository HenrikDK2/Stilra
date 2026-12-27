//! Native cache identity distinguishes worktrees but resolves aliases of the same checkout.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_tool_common::testing::TempDir;

const SCRIPT: &str = "set -euo pipefail; original=$PWD; source \"$1/tools/scripts/dev/cloud-env\"; \
    [[ $PWD = \"$original\" ]]; [[ -z ${CARGO_TARGET_DIR:-}${CARGO_BUILD_TARGET_DIR:-} ]]; \
    printf '%s' \"${CARGO_BUILD_BUILD_DIR:-}\"";
const INPUTS: [&str; 4] = [
    "nix/rust-toolchain.toml",
    "Cargo.lock",
    ".cargo/config.toml",
    "tools/scripts/dev/mold-linker",
];

fn source_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run(fixture: &Path, tree: &Path, script: &str, private: Option<&str>) -> String {
    let mut command = Command::new("bash");
    command
        .args(["-c", script, "bash"])
        .arg(tree)
        .current_dir(fixture)
        .env("STILRA_CLOUD_CACHE", fixture.join("shared cache"))
        .env("STILRA_CLOUD_TOOLS", fixture.join("no-tools"))
        .env("STILRA_DEV_BIN", env!("CARGO_BIN_EXE_stilra-dev"));

    for name in [
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_BUILD_DIR",
        "WM_COLD_TARGET",
    ] {
        command.env_remove(name);
    }

    if let Some(name) = private {
        command.env(name, "private");
    }

    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn native_cloud_cache_uses_canonical_worktree_identity() {
    let temp = TempDir::new("cloud-env");
    let fixture = temp.path();
    let root = source_root();

    for tree in ["first", "second tree"] {
        fs::create_dir_all(fixture.join(tree).join(".git")).unwrap();

        for path in [
            "tools/scripts/dev/cloud-env",
            "tools/scripts/dev/stilra-dev",
            "tools/scripts/dev/mold-linker",
            "nix/rust-toolchain.toml",
            ".cargo/config.toml",
            "Cargo.lock",
        ] {
            let target = fixture.join(tree).join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(root.join(path), target).unwrap();
        }

        symlink(
            env!("CARGO_BIN_EXE_dev-fixture-packages"),
            fixture.join(tree).join("tools/scripts/dev/cloud-packages"),
        )
        .unwrap();
    }

    symlink(fixture.join("first"), fixture.join("first alias")).unwrap();
    let build = |name: &str| run(fixture, &fixture.join(name), SCRIPT, None);
    let first = build("first");
    assert!(
        first.starts_with(&format!(
            "{}/build-",
            fixture.join("shared cache").display()
        )),
        "{first}"
    );
    assert_eq!(build("first alias"), first);
    let second = build("second tree");
    assert_ne!(second, first);
    fs::write(fixture.join("second tree/unrelated.rs"), "").unwrap();
    assert_eq!(build("second tree"), second);

    for path in INPUTS {
        let changed = fixture.join("second tree").join(path);
        let mut text = fs::read(&changed).unwrap();
        text.extend(b"\n# changed input\n");
        fs::write(&changed, text).unwrap();
        assert_ne!(build("second tree"), second, "{path}");
        fs::copy(fixture.join("first").join(path), changed).unwrap();
    }

    let print =
        "source \"$1/tools/scripts/dev/cloud-env\"; printf '%s' \"${CARGO_BUILD_BUILD_DIR:-}\"";

    for variable in [
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_BUILD_DIR",
        "WM_COLD_TARGET",
    ] {
        let actual = run(fixture, &fixture.join("first"), print, Some(variable));
        let wanted = if variable == "CARGO_BUILD_BUILD_DIR" {
            "private"
        } else {
            ""
        };
        assert_eq!(actual, wanted, "{variable}");
    }

    // Native installation and the recipe compatibility job share the reviewed version.
    let version = run(
        fixture,
        &fixture.join("first"),
        "source \"$1/tools/scripts/dev/cloud-env\"; printf '%s' \"$just_version\"",
        None,
    );
    let policy = fs::read_to_string(root.join(".github/actions/setup/action.yml")).unwrap();
    assert!(policy.contains(&format!("just/releases/download/{version}/just-{version}-")));
}
