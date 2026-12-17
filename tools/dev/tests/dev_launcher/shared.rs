//! Shared target directories, symlinked inputs, concurrent launches and unrelated output
//! preservation.

use super::support::{Fixture, copy_tree, env_of, exec, identity, merged, read, rewrite};
use std::fs;
use std::path::{Path, PathBuf};

fn shared_targets(fx: &mut Fixture) -> (PathBuf, std::collections::BTreeMap<String, String>) {
    fx.group("shared-targets");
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
    (second, shared)
}

fn symlinks(fx: &mut Fixture) {
    fx.group("symlink-and-artifact-validation");
    let piece = fx.root.join("tools/dev/src/piece.rs");
    let piece_target = piece.with_file_name("linked.rs");
    fs::write(&piece_target, read(&piece)).unwrap();
    fs::remove_file(&piece).unwrap();
    std::os::unix::fs::symlink("linked.rs", &piece).unwrap();
    assert_eq!(fx.dev().field("piece"), "piece-two");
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

fn concurrent(fx: &mut Fixture, second: &Path, shared: &super::support::Env) {
    fx.group("concurrent-launches");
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

fn preservation(fx: &mut Fixture) {
    fx.group("unrelated-and-release-preservation");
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

pub fn check(fx: &mut Fixture) {
    let (second, shared) = shared_targets(fx);
    symlinks(fx);
    concurrent(fx, &second, &shared);
    preservation(fx);
}
