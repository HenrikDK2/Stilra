//! A same-version compiler change must rebuild related units and reject opaque reuse.

use super::support::{
    Env, Fixture, Identity, env_of, exec, flag, identity, merged, owners, phase, read, stamp_file,
    stamp_of, which,
};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use stilra_tool_common::json::Json;

const BUILD: [&str; 5] = [
    "build",
    "--quiet",
    "--locked",
    "--message-format=json",
    "-p",
];

type Protected = HashMap<String, Identity>;
type Saved = Vec<(PathBuf, Vec<u8>)>;

/// Install the `version` rustc stand-in at `proxy/rustc`, optionally keeping the old timestamps.
pub fn install(fx: &Fixture, proxy: &Path, version: &str, keep_times: bool) {
    let current = proxy.join("rustc");
    let times = if keep_times {
        fs::metadata(&current).ok()
    } else {
        None
    };
    let candidate = proxy.join("rustc-next");
    fs::copy(
        fx.source.join(format!(
            "tools/launch/tests/fixtures/launcher-rustc-{version}.sh"
        )),
        &candidate,
    )
    .unwrap();
    if let Some(meta) = times {
        let stamp = fs::FileTimes::new()
            .set_accessed(meta.accessed().unwrap())
            .set_modified(meta.modified().unwrap());
        fs::File::options()
            .write(true)
            .open(&candidate)
            .unwrap()
            .set_times(stamp)
            .unwrap();
    }
    fs::rename(&candidate, current).unwrap();
}

pub fn build_args(package: &str, release: bool) -> Vec<&str> {
    let mut args = BUILD.to_vec();
    args.push(package);
    if release {
        args.push("--release");
    }
    args
}

pub fn protect(fx: &Fixture, root: &Path, env: &Env) -> Protected {
    let mut units = fx.artifacts(root, env, &build_args("fixture-unrelated", false));
    units.extend(fx.artifacts(root, env, &build_args("stilra-dev", true)));
    let names = units.iter().flat_map(|unit| {
        unit.get("filenames")
            .items()
            .iter()
            .map(|n| n.as_str().unwrap().to_owned())
    });
    names.map(|name| (name.clone(), identity(&name))).collect()
}

pub fn unchanged(protected: &Protected) -> bool {
    protected
        .iter()
        .all(|(path, record)| identity(path) == *record)
}

fn prepare(fx: &Fixture, env: &Env) -> (Saved, Protected) {
    let root = &fx.root;
    let paths = [
        "Cargo.toml",
        "Cargo.lock",
        "tools/dev/src/main.rs",
        "tools/unrelated/Cargo.toml",
    ]
    .map(|n| root.join(n));
    let original: Saved = paths
        .iter()
        .map(|p| (p.clone(), fs::read(p).unwrap()))
        .collect();
    let main = String::from_utf8(original[2].1.clone()).unwrap();
    let probe = "fn main() {\nprintln!(\"compiler={}\", if cfg!(launcher_compiler_changed) { \"new\" } else { \"old\" });";
    fs::write(&paths[2], main.replacen("fn main() {", probe, 1)).unwrap();
    let legacy = root.join("tools/regex-old");
    fs::create_dir_all(legacy.join("src")).unwrap();
    fs::write(legacy.join("Cargo.toml"), "[package]\nname=\"regex-lite\"\nversion=\"0.1.8\"\nedition=\"2024\"\n[lints]\nworkspace=true\n").unwrap();
    fs::write(legacy.join("src/lib.rs"), "pub const LEGACY: usize = 8;\n").unwrap();
    let unrelated = String::from_utf8(original[3].1.clone()).unwrap();
    fs::write(&paths[3], format!("{unrelated}\n[dependencies]\nregex-old = {{ package=\"regex-lite\", path=\"../regex-old\" }}\n")).unwrap();
    fx.cargo(root, env, &["generate-lockfile", "--quiet", "--offline"]);
    (original, protect(fx, root, env))
}

fn invocations(log: &Path) -> Vec<String> {
    read(log).lines().map(str::to_owned).collect()
}

/// Both stand-ins report the same version, yet v2 compiles with an extra cfg.
fn replacement(fx: &Fixture, proxy: &Path, settings: &Env, log: &Path, protected: &Protected) {
    let env = merged(&fx.env, settings);
    assert_eq!(fx.call("dev").envs(settings).run().field("compiler"), "old");
    let old_key = text_key(&fx.stamp(&fx.root.join(".target")));
    let query = |fx: &Fixture| {
        let out = exec(proxy.join("rustc"), &["-Vv"], &fx.outside, &env);
        assert_eq!(out.code, 0, "{}", out.stderr);
        out.stdout
    };
    let version = query(fx);
    install(fx, proxy, "v2", true);
    assert_eq!(query(fx), version);
    fs::write(log, "").unwrap();
    let data = fx.call("dev").envs(settings).run();
    assert!(data.field("compiler") == "new" && data.count("clean") == 1);
    assert_eq!(data.count("build"), 2);
    let seen = invocations(log);
    assert!(
        ["regex_lite", "stilra_tool_common", "stilra_dev"]
            .iter()
            .all(|name| seen.iter().any(|s| s == name)),
        "{seen:?}"
    );
    let stamp = fx.stamp(&fx.root.join(".target"));
    assert_ne!(text_key(&stamp), old_key);
    assert!(flag(&stamp, "eligible"));
    fs::write(log, "").unwrap();
    assert!(fx.call("dev").envs(settings).run().commands.is_empty() && read(log).is_empty());
    assert!(unchanged(protected));
}

fn text_key(stamp: &Json) -> String {
    stamp.get("compiler_key").write()
}

fn opaque(fx: &Fixture, settings: &Env, proxy: &Path) {
    let root = &fx.root;
    let (manifest, lock) = (root.join("Cargo.toml"), root.join("Cargo.lock"));
    let original = (fs::read(&manifest).unwrap(), fs::read(&lock).unwrap());
    let (patch, target) = (
        fx.base.join("compiler-opaque"),
        fx.base.join("opaque target"),
    );
    let settings = merged(
        settings,
        &env_of(&[("CARGO_TARGET_DIR", &target.display().to_string())]),
    );
    let env = merged(&fx.env, &settings);
    fs::create_dir_all(patch.join("src")).unwrap();
    fs::write(patch.join("Cargo.toml"), "[package]\nname=\"regex-lite\"\nversion=\"0.1.9\"\nedition=\"2024\"\n[features]\nstd=[]\nstring=[]\n").unwrap();
    fs::write(patch.join("src/lib.rs"), "pub const OPAQUE: usize = 9;\n").unwrap();
    let text = String::from_utf8(original.0.clone()).unwrap();
    fs::write(
        &manifest,
        format!(
            "{text}\n[patch.crates-io]\nregex-lite={{path=\"{}\"}}\n",
            patch.display()
        ),
    )
    .unwrap();
    fx.cargo(root, &env, &["generate-lockfile", "--quiet", "--offline"]);
    assert_eq!(
        fx.call("dev").envs(&settings).run().field("compiler"),
        "new"
    );
    let (owner, state) = (owners(&target), stamp_file(&target, "dev"));
    let before = (fs::read(&owner).unwrap(), fs::read(&state).unwrap());
    install(fx, proxy, "v1", true);
    let result = fx.call("dev").envs(&settings).status(1).run();
    assert!(result.out.stderr.contains("unsupported dependency") && result.out.stdout.is_empty());
    assert!(
        result
            .out
            .stderr
            .contains(&patch.join("Cargo.toml").display().to_string())
    );
    assert!(
        result
            .out
            .stderr
            .contains("clean that dependency's development artifacts")
    );
    assert!(!result.clean() && before == (fs::read(&owner).unwrap(), fs::read(&state).unwrap()));
    fx.cargo(
        root,
        &env,
        &[
            "clean",
            "--quiet",
            "--locked",
            "--profile",
            "dev",
            "-p",
            "regex-lite@0.1.9",
        ],
    );
    assert_eq!(
        fx.call("dev").envs(&settings).run().field("compiler"),
        "old"
    );
    assert!(!flag(&Json::parse(&read(&state)).unwrap(), "eligible"));
    assert!(!fx.call("dev").envs(&settings).run().clean());
    fs::write(&manifest, original.0).unwrap();
    fs::write(&lock, original.1).unwrap();
}

fn redirected(fx: &Fixture, settings: &Env) {
    let proxy = fx.base.join("compiler-proxy");
    let config = fx.root.join(".cargo/config.toml");
    let original = read(&config);
    for mode in ["environment", "config"] {
        let target = fx.base.join(format!("redirected {mode}"));
        let mut options = merged(
            settings,
            &env_of(&[
                ("PATH", &fx.env["PATH"]),
                ("CARGO_TARGET_DIR", &target.display().to_string()),
            ]),
        );
        if mode == "environment" {
            options.insert("RUSTC".into(), proxy.join("rustc").display().to_string());
        } else {
            let line = format!("[build]\nrustc=\"{}\"", proxy.join("rustc").display());
            fs::write(&config, original.replace("[build]", &line)).unwrap();
        }
        install(fx, &proxy, "v1", true);
        assert_eq!(fx.call("dev").envs(&options).run().field("compiler"), "old");
        let saved = stamp_of(&target, "dev");
        assert!(
            matches!(saved.get("compiler"), Json::Null)
                && matches!(saved.get("compiler_key"), Json::Null)
        );
        assert!(!flag(&saved, "eligible"));
        let (owner, ready) = (owners(&target), stamp_file(&target, "dev"));
        let before = (fs::read(&owner).unwrap(), fs::read(&ready).unwrap());
        let table = Json::parse(&String::from_utf8(before.0.clone()).unwrap()).unwrap();
        assert!(
            table
                .fields()
                .iter()
                .all(|(_, value)| matches!(value.get("compiler"), Json::Null))
        );
        install(fx, &proxy, "v2", true);
        let result = fx.call("dev").envs(&options).status(1).run();
        assert!(
            result
                .out
                .stderr
                .contains("redirected or unidentified compiler")
        );
        assert!(result.out.stdout.is_empty() && !result.clean());
        assert!(before == (fs::read(&owner).unwrap(), fs::read(&ready).unwrap()));
    }
    fs::write(&config, original).unwrap();
}

pub fn check(fx: &mut Fixture) {
    fx.group("compiler");
    let proxy = fx.base.join("compiler-proxy");
    fs::create_dir_all(&proxy).unwrap();
    let log = fx.base.join("compiler-invocations");
    let rustc = which("rustc", &fx.env["PATH"]).expect("rustc on PATH");
    let path = format!("{}:{}", proxy.display(), fx.env["PATH"]);
    let settings = env_of(&[
        ("PATH", &path),
        ("LAUNCHER_TEST_RUSTC", &rustc.display().to_string()),
        ("LAUNCHER_TEST_RUSTC_LOG", &log.display().to_string()),
    ]);
    install(fx, &proxy, "v1", false);
    let (original, protected) = {
        let _t = phase("compiler-prepare");
        prepare(fx, &merged(&fx.env, &settings))
    };
    {
        let _t = phase("compiler-replacement");
        replacement(fx, &proxy, &settings, &log, &protected);
    }
    {
        let _t = phase("compiler-native");
        super::native::check(fx, &settings);
    }
    {
        let _t = phase("compiler-opaque");
        opaque(fx, &settings, &proxy);
    }
    assert!(unchanged(&protected));
    {
        let _t = phase("compiler-redirected");
        redirected(fx, &settings);
    }
    for (path, contents) in original {
        fs::write(path, contents).unwrap();
    }
    fs::remove_dir_all(fx.root.join("tools/regex-old")).unwrap();
    fx.dev();
}
