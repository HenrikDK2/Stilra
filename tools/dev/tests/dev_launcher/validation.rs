//! Real Cargo regressions for mutable selection and unsupported local dependencies.

use super::support::{Env, Fixture, env_of, exec, flag, owners, phase, read, stamp_file, text};
use std::fs;
use std::path::Path;
use stilra_tool_common::json::Json;

/// Env that makes the Cargo proxy copy `contents` over `destination` once, after `phase` ran.
pub fn swap(base: &Path, phase: &str, destination: &Path, contents: &str) -> Env {
    let replacement = base.join(format!(
        "replace-{}",
        destination.file_name().unwrap().to_string_lossy()
    ));
    let token = base.join("replace-once");
    fs::write(&replacement, contents).unwrap();
    fs::write(&token, "").unwrap();
    env_of(&[
        ("LAUNCHER_TEST_SWAP_AFTER", phase),
        (
            "LAUNCHER_TEST_SWAP_SOURCE",
            &replacement.display().to_string(),
        ),
        (
            "LAUNCHER_TEST_SWAP_DESTINATION",
            &destination.display().to_string(),
        ),
        ("LAUNCHER_TEST_SWAP_ONCE", &token.display().to_string()),
    ])
}

fn check_patch(fx: &Fixture) {
    let root = &fx.root;
    assert!(
        !fx.stamp(&root.join(".target"))
            .get("registry")
            .items()
            .is_empty(),
        "the registry must already be populated"
    );
    let patch = fx.base.join("regex-patch");
    fs::create_dir_all(patch.join("src")).unwrap();
    fs::write(patch.join("Cargo.toml"), "[package]\nname=\"regex-lite\"\nversion=\"0.1.9\"\nedition=\"2024\"\n[features]\nstd=[]\nstring=[]\n").unwrap();
    fs::write(
        patch.join("src/lib.rs"),
        "pub const PATCHED: &str = \"local-regex-patch\";\n",
    )
    .unwrap();
    let paths = ["Cargo.toml", "Cargo.lock", "tools/common/src/lib.rs"].map(|name| root.join(name));
    let original = paths.clone().map(|path| fs::read(path).unwrap());
    let manifest = String::from_utf8(original[0].clone()).unwrap();
    fs::write(
        &paths[0],
        format!(
            "{manifest}\n[patch.crates-io]\nregex-lite = {{ path = \"{}\" }}\n",
            patch.display()
        ),
    )
    .unwrap();
    fs::write(&paths[2], "pub const VALUE: &str = regex_lite::PATCHED;\n").unwrap();
    fx.cargo(root, &fx.env, &["generate-lockfile", "--offline"]);
    assert_eq!(fx.dev().field("common"), "local-regex-patch");
    assert!(!flag(&fx.stamp(&root.join(".target")), "eligible"));
    assert_eq!(fx.dev().count("build"), 1);
    for (path, contents) in paths.iter().zip(original) {
        fs::write(path, contents).unwrap();
    }
    fx.dev();
}

fn check_routes(fx: &Fixture) {
    let (root, base) = (&fx.root, &fx.base);
    let config = root.join(".cargo/config.toml");
    let original = read(&config);
    let configured = |target: &Path| {
        original.replace(
            "target-dir = \".target\"",
            &format!("target-dir = \"{}\"", target.display()),
        )
    };
    for step in ["metadata", "build"] {
        let (old, new) = (
            root.join(format!("old-final-{step}")),
            root.join(format!("new-final-{step}")),
        );
        fs::write(&config, configured(&old)).unwrap();
        fx.dev();
        let owner = owners(&old);
        let saved = fs::read(&owner).unwrap();
        let state = stamp_file(&old, "dev");
        let saved_state = fs::read(&state).unwrap();
        let extra = swap(base, step, &config, &configured(&new));
        let data = fx.call("dev").envs(&extra).run();
        assert!(
            data.field("exe") == new.join("debug/stilra-dev").display().to_string()
                && data.count("metadata") >= 3
        );
        let stamp = super::support::stamp_of(&new, "dev");
        assert!(
            text(&stamp, "target") == new.display().to_string()
                && text(&stamp, "build_directory") == new.display().to_string()
        );
        assert!(fs::read(&owner).unwrap() == saved && fs::read(&state).unwrap() == saved_state);
        assert!(fx.call("dev").envs(&extra).run().commands.is_empty());
    }
    let (old, new) = (root.join("old-intermediate"), root.join("new-intermediate"));
    fs::write(
        &config,
        original.replace(
            "[build]",
            &format!("[build]\nbuild-dir = \"{}\"", old.display()),
        ),
    )
    .unwrap();
    fx.dev();
    let owner = owners(&old);
    let saved = fs::read(&owner).unwrap();
    let replacement = original.replace(
        "[build]",
        &format!("[build]\nbuild-dir = \"{}\"", new.display()),
    );
    let data = fx
        .call("dev")
        .envs(&swap(base, "build", &config, &replacement))
        .run();
    assert!(data.count("metadata") >= 3 && fs::read(&owner).unwrap() == saved);
    let stamp = fx.stamp(&root.join(".target"));
    assert_eq!(text(&stamp, "build_directory"), new.display().to_string());
    assert!(!flag(&stamp, "eligible"));
    fs::write(&config, original).unwrap();
    fx.dev();
}

fn check_toolchain(fx: &mut Fixture) {
    let (root, base) = (fx.root.clone(), fx.base.clone());
    let selected = fx.env.remove("RUSTUP_TOOLCHAIN");
    let selector = root.join("rust-toolchain.toml");
    let contents = "[toolchain]\npath=\"/missing/launcher-toolchain\"\n";
    // rustup proxies interpret this file; standalone Nix compilers do not.
    fs::write(&selector, contents).unwrap();
    let path = fx.env["PATH"].clone();
    let rustc = super::support::which("rustc", &path).expect("rustc on PATH");
    let probes = [
        exec(&fx.env["LAUNCHER_TEST_CARGO"], &["-V"], &root, &fx.env),
        exec(rustc, &["-Vv"], &root, &fx.env),
    ];
    for probe in &probes {
        assert!(
            probe.code == 0 || probe.code == 1,
            "{} {}",
            probe.code,
            probe.stderr
        );
    }
    let rejected = probes.iter().any(|probe| probe.code != 0);
    fs::remove_file(&selector).unwrap();
    let baseline = fx.dev();
    let target = root.join(".target");
    let owner = owners(&target);
    let state = stamp_file(&target, "dev");
    let before = (fs::read(&owner).unwrap(), fs::read(&state).unwrap());
    let extra = swap(&base, "build", &selector, contents);
    let result = fx
        .call("dev")
        .envs(&extra)
        .status(i32::from(rejected))
        .run();
    assert!(
        result.count("metadata") >= if rejected { 2 } else { 3 },
        "{:?}",
        result.commands
    );
    assert_eq!(
        result.count("build"),
        if rejected { 1 } else { 2 },
        "{:?}",
        result.commands
    );
    if rejected {
        assert!(result.out.stdout.is_empty());
        assert!(before == (fs::read(&owner).unwrap(), fs::read(&state).unwrap()));
    } else {
        assert_eq!(result.fields, baseline.fields);
        assert_ne!(fs::read(&state).unwrap(), before.1);
        let published = Json::parse(&read(&state)).unwrap();
        let key = selector.display().to_string();
        assert!(
            published
                .get("files")
                .fields()
                .iter()
                .any(|(name, _)| *name == key)
        );
        let warm = fx.call("dev").envs(&extra).run();
        assert!(warm.fields == baseline.fields && warm.commands.is_empty());
    }
    let _ = fs::remove_file(&selector);
    if let Some(selected) = selected {
        fx.env.insert("RUSTUP_TOOLCHAIN".into(), selected);
    }
    fx.dev();
}

fn check_compiler_selection(fx: &Fixture) {
    fx.dev();
    let target = fx.root.join(".target");
    let (owner, state) = (owners(&target), stamp_file(&target, "dev"));
    let before = (fs::read(&owner).unwrap(), fs::read(&state).unwrap());
    let selector = fx.root.join(".cargo/config.toml");
    let original = read(&selector);
    let missing = fx.base.join("missing compiler");
    // Cargo honors this selector with both direct Nix compilers and Rustup proxies.
    let text_of = Json::Str(missing.display().to_string()).write();
    let extra = swap(
        &fx.base,
        "build",
        &selector,
        &original.replace("[build]", &format!("[build]\nrustc={text_of}")),
    );
    let result = fx.call("dev").envs(&extra).status(101).run();
    assert!(result.out.stderr.contains(&missing.display().to_string()));
    assert!(result.out.stdout.is_empty() && result.count("metadata") >= 2);
    assert!(before == (fs::read(&owner).unwrap(), fs::read(&state).unwrap()));
    fs::write(&selector, original).unwrap();
    fx.dev();
}

fn corrupt(state: &Json, key: &str, value: Json) -> String {
    let Json::Obj(fields) = state else {
        unreachable!()
    };
    let fields = fields
        .iter()
        .map(|(k, v)| (k.clone(), if k == key { value.clone() } else { v.clone() }))
        .collect();
    Json::Obj(fields).write()
}

fn check_corrupt_stamps(fx: &Fixture) {
    let state = stamp_file(&fx.root.join(".target"), "dev");
    let original = Json::parse(&read(&state)).unwrap();
    let mut invalid = vec!["{".to_owned(), "[]".to_owned()];
    for (key, value) in [
        ("target", Json::Arr(vec![])),
        ("build_directory", Json::Null),
        ("binary", Json::Arr(vec![])),
        ("files", Json::Obj(vec![])),
        ("eligible", Json::Str("invalid".into())),
        ("build_directory", Json::Str("relative".into())),
    ] {
        invalid.push(corrupt(&original, key, value));
    }
    let mut files_changed = original.get("files").fields().to_vec();
    files_changed[0].1 = Json::Arr(vec![]);
    invalid.push(corrupt(&original, "files", Json::Obj(files_changed)));
    for contents in invalid {
        fs::write(&state, contents).unwrap();
        let data = fx.dev();
        assert!(
            data.count("metadata") > 0 && data.count("build") > 0,
            "{:?}",
            data.commands
        );
        assert!(fx.dev().commands.is_empty());
    }
}

pub fn check(fx: &mut Fixture) {
    fx.group("validation");
    {
        let _t = phase("validation-patch");
        check_patch(fx);
    }
    {
        let _t = phase("validation-routes");
        check_routes(fx);
    }
    {
        let _t = phase("validation-compiler-selection");
        check_toolchain(fx);
        check_compiler_selection(fx);
    }
    let _t = phase("validation-corrupt-stamps");
    check_corrupt_stamps(fx);
}
