//! Launch contracts, input invalidation, missing inputs, configuration selection, build-script
//! mutation and registry corruption against real Cargo.

use super::support::{Fixture, flag, identity, read, rewrite, stamp_of};
use std::fs;
use std::path::{Path, PathBuf};

const TOOLS: [&str; 3] = ["dev", "bench", "launch"];

#[test]
fn launches_keep_their_contract() {
    let fx = Fixture::new();
    let bash = super::support::which("bash", &fx.env["PATH"]).expect("bash on PATH");
    let (root, outside) = (fx.root.clone(), fx.outside.display().to_string());
    for tool in TOOLS {
        let first = fx.call(tool).args(&["two words", "", "*", "--flag"]).run();
        assert_eq!(first.field("cwd"), outside);
        assert_eq!(first.field("args"), r#"["two words", "", "*", "--flag"]"#);
        assert_eq!(first.count("build"), 1, "{:?}", first.commands);
        let saved = stamp_of(&root.join(".target"), tool);
        assert!(
            flag(&saved, "eligible"),
            "{tool} not eligible: {}",
            saved.write()
        );
        assert!(
            fx.call(tool).run().commands.is_empty(),
            "warm launch must not invoke Cargo"
        );
        for target in [
            fx.base.join("private target").display().to_string(),
            "private relative".to_owned(),
        ] {
            let data = fx.call(tool).env("CARGO_TARGET_DIR", &target).run();
            let expected = if Path::new(&target).is_absolute() {
                PathBuf::from(&target)
            } else {
                root.join(&target)
            };
            assert_eq!(
                data.field("exe"),
                expected
                    .join("stilra-host")
                    .join(format!("stilra-{tool}"))
                    .display()
                    .to_string()
            );
            assert!(
                fx.call(tool)
                    .env("CARGO_TARGET_DIR", &target)
                    .run()
                    .commands
                    .is_empty()
            );
        }
        let script = r#"printf "cwd=%s\narg=<%s>\n" "$PWD" "$1"; exit 23"#;
        let over = fx
            .call(tool)
            .env(&format!("STILRA_{}_BIN", tool.to_uppercase()), &bash)
            .env("RUSTC", "/missing/compiler")
            .args(&["-c", script, "override", "two words"])
            .status(23)
            .run();
        assert!(over.commands.is_empty());
        assert!(over.out.stdout.contains("arg=<two words>") && over.out.stdout.contains(&outside));
    }
    assert_eq!(
        fx.call("dev")
            .args(&["fail"])
            .status(23)
            .run()
            .field("piece"),
        "piece-one"
    );
}

#[test]
fn changed_inputs_rebuild_only_what_they_affect() {
    let fx = Fixture::new();
    let root = fx.root.clone();
    for name in [
        "Cargo.toml",
        "tools/dev/Cargo.toml",
        ".cargo/config.toml",
        "Cargo.lock",
    ] {
        let executable = PathBuf::from(fx.dev().field("exe"));
        let before = identity(&executable);
        let path = root.join(name);
        rewrite(&path, &(read(&path) + "\n# launcher semantic no-op\n"));
        let again = fx.dev();
        assert!(
            !again.clean(),
            "semantic no-op forced a clean: {name} {:?}",
            again.commands
        );
        assert_eq!(
            identity(&executable),
            before,
            "semantic no-op recompiled {name}"
        );
        assert!(fx.dev().commands.is_empty());
    }
    let before = identity(fx.dev().field("exe"));
    let changed = fx.call("dev").env("LAUNCHER_UNUSED", "changed").run();
    assert!(!changed.clean() && identity(changed.field("exe")) == before);
    assert!(
        fx.call("dev")
            .env("LAUNCHER_UNUSED", "changed")
            .run()
            .commands
            .is_empty()
    );
    let candidates = fx.base.join("directory candidate");
    fs::create_dir_all(candidates.join("cargo")).unwrap();
    let custom = format!("{}:{}", candidates.display(), fx.env["PATH"]);
    let data = fx.call("dev").env("PATH", &custom).run();
    assert!(!data.clean() && data.field("piece") == "piece-one");
    assert!(
        fx.call("dev")
            .env("PATH", &custom)
            .run()
            .commands
            .is_empty()
    );
    rewrite(
        &root.join("tools/dev/src/piece.rs"),
        "pub const VALUE: &str = \"piece-two\";\n",
    );
    let data = fx.dev();
    assert!(data.field("piece") == "piece-two" && data.clean());
    assert!(fx.dev().commands.is_empty());
    rewrite(
        &root.join("libs/platform/keymap/src/us-de.xkb"),
        "keymap-two",
    );
    assert_eq!(fx.call("bench").run().field("asset"), "keymap-two");
    rewrite(
        &root.join("tools/common/src/lib.rs"),
        "pub const VALUE: &str = \"common-two\";\n",
    );
    for tool in TOOLS {
        assert_eq!(fx.call(tool).run().field("common"), "common-two");
    }
}

#[test]
fn missing_inputs_fail_until_they_return() {
    let fx = Fixture::built();
    for name in ["tools/dev/src/piece.rs", "Cargo.lock"] {
        let removed = fx.root.join(name);
        let contents = fs::read(&removed).unwrap();
        fs::remove_file(&removed).unwrap();
        assert!(fx.call("dev").status(101).run().out.stdout.is_empty());
        fs::write(&removed, contents).unwrap();
        assert_eq!(fx.dev().field("piece"), "piece-one");
    }
    let data = fx
        .call("dev")
        .env("LAUNCHER_COMPILE_VALUE", "updated")
        .run();
    assert_eq!(data.field("compile_env"), "updated");
    assert!(
        fx.call("dev")
            .env("LAUNCHER_COMPILE_VALUE", "updated")
            .run()
            .commands
            .is_empty()
    );
}

fn custom(fx: &Fixture) -> super::support::Call<'_> {
    fx.call("dev").env("RUSTFLAGS", "--cfg=launcher_fixture")
}

#[test]
fn cargo_configuration_selects_flags_and_directories() {
    let fx = Fixture::new();
    let root = fx.root.clone();
    let target = root.join(".target");
    assert_eq!(custom(&fx).run().field("flag"), "true");
    assert!(!flag(&fx.stamp(&target), "eligible"));
    assert_eq!(custom(&fx).run().count("build"), 1);
    assert_eq!(fx.dev().field("flag"), "false");
    let config = root.join(".cargo/config.toml");
    let original = read(&config);
    fs::write(
        &config,
        original.replace(
            "\"force-frame-pointers=yes\"",
            "\"force-frame-pointers=yes\", \"--cfg=launcher_fixture\"",
        ),
    )
    .unwrap();
    assert_eq!(fx.dev().field("flag"), "true");
    assert!(!flag(&fx.stamp(&target), "eligible"));
    fs::write(&config, &original).unwrap();
    assert_eq!(fx.dev().field("flag"), "false");
    fs::write(
        &config,
        original.replace(
            "target-dir = \".target\"",
            "target-dir = \"config selected\"",
        ),
    )
    .unwrap();
    assert_eq!(
        fx.dev().field("exe"),
        root.join("config selected/stilra-host/stilra-dev")
            .display()
            .to_string()
    );
    assert!(flag(&fx.stamp(&root.join("config selected")), "eligible"));
    assert!(fx.dev().commands.is_empty());
    fs::write(&config, &original).unwrap();
    let data = fx
        .call("dev")
        .env("CARGO_BUILD_TARGET", "x86_64-unknown-linux-gnu")
        .run();
    assert!(
        data.field("exe")
            .contains("/x86_64-unknown-linux-gnu/stilra-host/")
    );
    assert!(!flag(&fx.stamp(&target), "eligible"));
    let selected = || {
        fx.call("dev")
            .env("CARGO_BUILD_TARGET_DIR", "configured target")
    };
    assert_eq!(
        selected().run().field("exe"),
        root.join("configured target/stilra-host/stilra-dev")
            .display()
            .to_string()
    );
    assert!(selected().run().commands.is_empty());
    assert!(
        fx.call("dev")
            .env("RUSTC", "/missing/compiler")
            .status(101)
            .run()
            .out
            .stdout
            .is_empty()
    );
    assert!(
        fx.call("dev")
            .env("RUSTFLAGS", "--definitely-invalid-flag")
            .status(101)
            .run()
            .out
            .stdout
            .is_empty()
    );
}
