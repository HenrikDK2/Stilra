use super::*;
use crate::common::testing::TempDir;
use std::fs;
use std::os::unix::fs::PermissionsExt;

fn write(root: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// The toolchain directory of the `cargo` on `PATH`.
fn installed() -> PathBuf {
    let cargo = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("cargo"))
        .find(|cargo| cargo.is_file())
        .unwrap();
    cargo.ancestors().nth(2).unwrap().to_path_buf()
}

/// `helper` turns on the feature of `app` that uses `probe`; `app` ships without it.
#[test]
fn code_that_only_another_crates_features_use_is_reported() {
    let dir = TempDir::new("check-shipped");
    let manifest = |name: &str, rest: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{rest}")
    };
    let app = manifest("app", "[features]\ntesting = []\n");
    let helper = manifest(
        "helper",
        "[dependencies]\napp = { path = \"../app\", features = [\"testing\"] }\n",
    );
    let unused = "mod inner {\n    pub(crate) fn probe() {}\n}\n\
                  #[cfg(feature = \"testing\")]\npub fn test() {\n    inner::probe();\n}\n";
    write(
        dir.path(),
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"app\", \"helper\"]\nresolver = \"3\"\n",
            ),
            ("app/Cargo.toml", &app),
            ("app/src/lib.rs", unused),
            ("app/src/main.rs", "fn main() {}\n"),
            ("helper/Cargo.toml", &helper),
            ("helper/src/main.rs", "fn main() {\n    app::test();\n}\n"),
        ],
    );
    let lock = Command::new("cargo")
        .args(["generate-lockfile", "--offline", "--quiet"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    assert!(lock.success());

    let packages = names(&["app", "helper"]);
    assert_eq!(
        broken(dir.path(), &installed(), &packages).unwrap(),
        ["app"]
    );
}

/// A stand-in cargo that writes down how it was called and fails for `bad`.
#[test]
fn every_package_is_checked_alone_with_the_release_compiler() {
    let dir = TempDir::new("check-shipped");
    let cargo = dir.path().join("release/bin/cargo");
    write(
        dir.path(),
        &[(
            "release/bin/cargo",
            "#!/bin/sh\necho \"$*|${PATH%%:*}|$CARGO_RESOLVER_FEATURE_UNIFICATION|$RUSTFLAGS|$CARGO_TARGET_DIR\" >> calls\n\
             case $* in *bad*) exit 1 ;; esac\n",
        )],
    );
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();

    let packages = names(&["bad", "good"]);
    let root = dir.path();
    assert_eq!(
        broken(root, &root.join("release"), &packages).unwrap(),
        ["bad"]
    );

    let root = root.display();
    let call = |package: &str| {
        format!(
            "check --quiet --release --locked --bins -p {package}|{root}/release/bin|package|\
             -C force-frame-pointers=yes -D warnings|{root}/.target/shipped\n"
        )
    };
    assert_eq!(
        fs::read_to_string(dir.path().join("calls")).unwrap(),
        call("bad") + &call("good")
    );
}
