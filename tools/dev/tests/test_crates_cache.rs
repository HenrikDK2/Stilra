//! A small Cargo workspace and a sandbox stand-in that exposes what each test run uses.

use crate::support::Repo;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};
use stilra_tool_common::json::Json;

const SANDBOX: &str = r#"#!/bin/sh
set -eu
test "$1" = env
shift
case "${1:-}" in
    RUST_TEST_THREADS=*) export "$1"; shift;;
esac
if test "$1" = -0; then
    dump=$(command -v env)
    exec "$dump" -i "PATH=$PWD/.target/runtime" "LANG=$LANG" "RUST_TEST_THREADS=${RUST_TEST_THREADS:-}" "$dump" -0
fi
test "$1" = cargo
shift
phase=$1
shift
if test "$phase" = nextest; then phase=$1; shift; fi
profile=dev
wallpaper=false
while test "$#" -gt 0; do
    case "$1" in
        --cargo-profile|--profile) profile=$2; shift;;
        stilra-wallpaper) wallpaper=true;;
    esac
    shift
done
printf '%s %s\n' "$phase" "$profile" >> .target/calls
profile_dir=$profile
if test "$profile_dir" = dev; then profile_dir=debug; fi
dir=.target/$profile_dir
case "$phase" in
    flow-build)
        cp .target/desired-wm "$dir/journey-wm"
        if "$wallpaper"; then cp .target/desired-wallpaper "$dir/stilra-wallpaper"; fi;;
    list) cat "$dir/inventory.json";;
    run)
        if test -f .target/change-portal; then
            cp .target/change-portal "$dir/portal"
            rm .target/change-portal
        fi;;
    *) exit 70;;
esac
"#;

struct Fixture(Repo);

impl Fixture {
    fn new() -> Self {
        let repo = Repo::new("main", "test cache with spaces");
        repo.write(
            "Cargo.toml",
            "[workspace]\nresolver='2'\nmembers=['files', 'journey']\n",
        );
        repo.write(
            "files/Cargo.toml",
            "[package]\nname='fixture-files'\nversion='0.1.0'\n\n\
             [dev-dependencies]\nstilra-journey={path='../journey'}\n\n\
             [package.metadata.stilra-test-cache]\nintegration=true\n",
        );
        repo.write("files/src/bin/portal.rs", "fn main() {}\n");
        repo.write("files/tests/portal.rs", "#[test] fn chooser() {}\n");
        repo.write(
            "journey/Cargo.toml",
            "[package]\nname='stilra-journey'\nversion='0.1.0'\n",
        );
        repo.write("journey/src/lib.rs", "");
        repo.write(
            "Cargo.lock",
            "version=4\n[[package]]\nname='fixture-files'\nversion='0.1.0'\ndependencies=['stilra-journey']\n\
             [[package]]\nname='stilra-journey'\nversion='0.1.0'\n",
        );
        for (name, script) in [
            ("tools/scripts/dev/sandbox", SANDBOX),
            ("tools/scripts/dev/run", "#!/bin/sh\nshift 2\nexec \"$@\"\n"),
        ] {
            repo.write(name, script);
            fs::set_permissions(repo.dir.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }

        for profile in ["debug", "bench-fast"] {
            let quote = |name| Json::Str(repo.dir.join(name).display().to_string()).write();
            let target = quote(".target");
            let executable = quote(&format!(".target/{profile}/deps/portal-test"));
            let inventory = format!(
                r#"{{"test-count":1,"rust-build-meta":{{"target-directory":{target},"base-output-directories":["{profile}"],"non-test-binaries":{{"fixture-files-id":[{{"name":"portal","kind":"bin-exe","path":"{profile}/portal","build-platform":"target"}}]}}}},"rust-suites":{{"fixture-files::portal":{{"package-id":"fixture-files-id","package-name":"fixture-files","binary-path":{executable},"kind":"test","status":"listed","build-platform":"target","testcases":{{"chooser":{{"filter-match":{{"status":"matches"}}}}}}}}}}}}"#,
            );
            repo.write(&format!(".target/{profile}/inventory.json"), &inventory);
            repo.write(
                &format!(".target/{profile}/deps/portal-test"),
                "test binary",
            );
            repo.write(&format!(".target/{profile}/portal"), "portal one");
            repo.write(
                &format!(".target/{profile}/stilra-wallpaper"),
                "stale wallpaper",
            );
        }

        repo.write(".target/runtime/dbus-daemon", "#!/bin/sh\necho one\n");
        fs::set_permissions(
            repo.dir.join(".target/runtime/dbus-daemon"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        repo.write(".target/desired-wm", "current compositor");
        repo.write(".target/desired-wallpaper", "current wallpaper");
        repo.write("tools/fixtures/standard-config", "desktop fixture");
        repo.write("tools/fixtures/wallpaper.png", "image fixture");
        Self(repo)
    }

    fn run(&self, profile: &str, lang: &str) -> Output {
        let output = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
            .args(["test-crates", "--no-doc", "-p", "fixture-files"])
            .env("CARGO_TARGET_DIR", ".target")
            .env("STILRA_TEST_PROFILE", profile)
            .env("LANG", lang)
            .env_remove("WM_PROFILE")
            .current_dir(&self.0.dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.0.dir.join(".target/calls")).unwrap()
    }

    fn count_runs(&self) -> usize {
        self.calls()
            .lines()
            .filter(|row| row.starts_with("run "))
            .count()
    }
}

#[test]
fn refreshes_the_selected_profile_before_checking_a_warm_pass() {
    let fixture = Fixture::new();
    fixture.run("bench-fast", "C");
    assert_eq!(
        fixture.calls(),
        "flow-build bench-fast\nlist bench-fast\nrun bench-fast\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.0.dir.join(".target/bench-fast/stilra-wallpaper")).unwrap(),
        "current wallpaper"
    );
    assert_eq!(
        fs::read_to_string(fixture.0.dir.join(".target/debug/stilra-wallpaper")).unwrap(),
        "stale wallpaper"
    );
    fixture.run("bench-fast", "C");
    assert_eq!(fixture.count_runs(), 1);
    fixture
        .0
        .write(".target/desired-wallpaper", "changed wallpaper");
    fixture.run("bench-fast", "C");
    assert_eq!(fixture.count_runs(), 2);
}

#[test]
fn portal_tools_and_the_effective_environment_invalidate_warm_passes() {
    let fixture = Fixture::new();
    fixture.run("dev", "C");
    fixture.run("dev", "C");
    assert_eq!(fixture.count_runs(), 1);

    fixture.0.write(".target/debug/portal", "portal two");
    fixture.run("dev", "C");
    assert_eq!(fixture.count_runs(), 2);
    fixture
        .0
        .write(".target/runtime/dbus-daemon", "#!/bin/sh\necho two\n");
    fixture.run("dev", "C");
    assert_eq!(fixture.count_runs(), 3);
    fixture.run("dev", "C.UTF-8");
    assert_eq!(fixture.count_runs(), 4);
    fixture.run("dev", "C.UTF-8");
    assert_eq!(fixture.count_runs(), 4);
}

#[test]
fn a_replaced_portal_cannot_publish_the_old_pass() {
    let fixture = Fixture::new();
    fixture.0.write(".target/change-portal", "portal two");
    fixture.run("dev", "C");
    fixture.0.write(".target/debug/portal", "portal one");
    fixture.run("dev", "C");
    assert_eq!(fixture.count_runs(), 2);
}

#[test]
fn mismatched_profile_paths_cannot_skip_a_suite() {
    for (from, to) in [
        ("debug/portal", "bench-fast/portal"),
        ("debug/deps/portal-test", "bench-fast/deps/portal-test"),
    ] {
        let fixture = Fixture::new();
        let path = fixture.0.dir.join(".target/debug/inventory.json");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from));
        fs::write(path, text.replace(from, to)).unwrap();

        fixture.run("dev", "C");
        fixture.run("dev", "C");
        assert_eq!(fixture.count_runs(), 2, "{to}");
    }
}

#[test]
fn an_inventory_for_another_profile_never_records_a_pass() {
    let fixture = Fixture::new();
    let target = fixture.0.dir.join(".target");
    fixture.run("bench-fast", "C");
    fs::copy(
        target.join("bench-fast/inventory.json"),
        target.join("debug/inventory.json"),
    )
    .unwrap();
    fixture.run("dev", "C");
    fixture.run("dev", "C");
    assert_eq!(fixture.count_runs(), 3);
}
