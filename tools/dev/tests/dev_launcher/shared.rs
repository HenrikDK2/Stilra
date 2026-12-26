//! Shared target directories, symlinked inputs, concurrent launches and unrelated output
//! preservation.

use super::support::{Env, Fixture, copy_tree, env_of, exec, identity, merged, read, rewrite};
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn checkouts_can_share_their_target_directories() {
    let fx = Fixture::new();
    let (root, base) = (fx.root.clone(), fx.base.clone());
    let second = base.join("second root");
    fs::create_dir_all(&second).unwrap();
    for name in ["tools", "libs", ".cargo", "nix"] {
        copy_tree(&root.join(name), &second.join(name));
    }
    for name in ["Cargo.toml", "Cargo.lock"] {
        fs::copy(root.join(name), second.join(name)).unwrap();
    }
    let dir = |name: &str| base.join(name).display().to_string();
    let shared = env_of(&[
        ("CARGO_TARGET_DIR", &dir("shared final")),
        ("CARGO_BUILD_BUILD_DIR", &dir("shared intermediate")),
    ]);
    for path in [&root, &second, &root] {
        let data = fx.call("dev").at(path).envs(&shared).run();
        assert_eq!(
            data.field("manifest"),
            path.join("tools/dev").display().to_string(),
            "{:?}",
            data.fields
        );
    }
    let native = |name: &str| merged(&shared, &env_of(&[("CARGO_TARGET_DIR", &dir(name))]));
    let (native_a, native_b) = (native("native final a"), native("native final b"));
    for (path, target) in [(&root, &native_a), (&second, &native_b)] {
        assert_eq!(
            fx.call("dev").at(path).envs(target).run().field("manifest"),
            path.join("tools/dev").display().to_string()
        );
        assert!(
            fx.call("dev")
                .at(path)
                .envs(target)
                .run()
                .commands
                .is_empty()
        );
    }
    assert_eq!(
        fx.call("dev").envs(&native_a).run().field("manifest"),
        root.join("tools/dev").display().to_string()
    );
    assert!(fx.call("dev").envs(&native_a).run().commands.is_empty());
    concurrent(&fx, &second, &shared);
}

#[test]
fn linked_inputs_are_followed_and_linked_outputs_replaced() {
    let fx = Fixture::built();
    let piece = fx.root.join("tools/dev/src/piece.rs");
    let piece_target = piece.with_file_name("linked.rs");
    fs::write(&piece_target, read(&piece)).unwrap();
    fs::remove_file(&piece).unwrap();
    std::os::unix::fs::symlink("linked.rs", &piece).unwrap();
    assert_eq!(fx.dev().field("piece"), "piece-one");
    rewrite(&piece_target, "pub const VALUE: &str = \"linked-value\";\n");
    assert_eq!(fx.dev().field("piece"), "linked-value");
    fs::remove_file(&piece_target).unwrap();
    assert!(fx.call("dev").status(101).run().out.stdout.is_empty());
    fs::write(&piece_target, "pub const VALUE: &str = \"linked-value\";\n").unwrap();
    let executable = PathBuf::from(fx.dev().field("exe"));
    fs::remove_file(&executable).unwrap();
    std::os::unix::fs::symlink(
        fx.source
            .join("tools/launch/tests/fixtures/launcher-poison.sh"),
        &executable,
    )
    .unwrap();
    assert_eq!(
        fx.dev().field("piece"),
        "linked-value",
        "untrusted output was executed"
    );
}

/// Two checkouts launched at the same time each run their own program.
fn concurrent(fx: &Fixture, second: &Path, shared: &Env) {
    let env = merged(&fx.env, shared);
    let (root, outside) = (fx.root.clone(), fx.outside.clone());
    let launch = |path: &Path| {
        let out = exec(
            path.join("tools/scripts/dev/lib/launcher"),
            &[path.display().to_string(), "stilra-dev".into()],
            &outside,
            &env,
        );
        assert_eq!(out.code, 0, "{}", out.stderr);
        let expected = format!("manifest={}", path.join("tools/dev").display());
        assert!(out.stdout.contains(&expected), "{}", out.stdout);
    };
    std::thread::scope(|scope| {
        let first = scope.spawn(|| [root.as_path(), second].map(launch));
        let other = scope.spawn(|| [second, root.as_path()].map(launch));
        first.join().unwrap();
        other.join().unwrap();
    });
}

#[test]
fn unrelated_and_release_outputs_are_left_alone() {
    let fx = Fixture::built();
    let root = fx.root.clone();
    fx.cargo(
        &root,
        &fx.env,
        &["build", "--quiet", "--locked", "-p", "fixture-unrelated"],
    );
    let unrelated = root.join(".target/debug/fixture-unrelated");
    let unrelated_before = identity(&unrelated);
    fx.cargo(
        &root,
        &fx.env,
        &[
            "build",
            "--quiet",
            "--locked",
            "--release",
            "-p",
            "stilra-dev",
        ],
    );
    let release = root.join(".target/release/stilra-dev");
    let before = identity(&release);
    rewrite(
        &root.join("tools/dev/src/piece.rs"),
        "pub const VALUE: &str = \"piece-three\";\n",
    );
    assert_eq!(fx.dev().field("piece"), "piece-three");
    assert_eq!(identity(&release), before, "release output changed");
    assert_eq!(
        identity(&unrelated),
        unrelated_before,
        "unrelated workspace output changed"
    );
}

/// Nextest resolves the executables before it starts running individual test cases.
/// Force a refresh between discovery and execution, without relying on process timing.
#[test]
fn launcher_refresh_preserves_discovered_tests_and_their_helper() {
    let fx = Fixture::built();
    let root = &fx.root;
    fx.cargo(root, &fx.env, &["build", "--locked", "-p", "stilra-dev"]);
    let helper = root.join(".target/debug/stilra-dev");
    let original = identity(&helper);
    let units = fx.artifacts(
        root,
        &fx.env,
        &[
            "test",
            "--locked",
            "--no-run",
            "--message-format=json",
            "-p",
            "stilra-tool-common",
            "-p",
            "stilra-dev",
        ],
    );
    let tests: Vec<_> = units
        .iter()
        .filter_map(|unit| unit.get("executable").as_str())
        .map(|path| (path, identity(path)))
        .collect();
    assert_eq!(tests.len(), 2);

    rewrite(
        &root.join("tools/common/src/lib.rs"),
        "pub const VALUE: &str = \"common-two\";\n",
    );
    let refresh = fx.dev();
    assert!(refresh.clean());
    assert_eq!(refresh.field("common"), "common-two");

    for (path, original) in tests {
        assert_eq!(identity(path), original);
        let run = exec(path, &["--list"], root, &fx.env);
        assert_eq!(run.code, 0, "{}", run.stderr);
    }

    assert_eq!(identity(helper), original);
    assert!(fx.dev().commands.is_empty());
}
