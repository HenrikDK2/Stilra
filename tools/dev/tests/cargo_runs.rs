//! Real Cargo checks retain feature isolation and caller resource limits.

use crate::support::Repo;
use std::process::{Command, Output};

fn check_packages(repo: &Repo) -> Output {
    let lock = Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(&repo.dir)
        .output()
        .unwrap();
    assert!(lock.status.success(), "{lock:?}");

    Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .arg("check-packages")
        .env("CARGO_BUILD_JOBS", "1")
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TARGET_DIR", repo.dir.join(".target"))
        .current_dir(&repo.dir)
        .output()
        .unwrap()
}

#[test]
fn package_checks_keep_features_separate_and_honor_job_limits() {
    let repo = Repo::new("test/packages", "packages");
    repo.write(
        "Cargo.toml",
        "[workspace]\nresolver = '2'\nmembers = ['libs/*', 'packages/*']\n",
    );
    repo.write(
        "libs/feature-contract/Cargo.toml",
        "[package]\nname = 'feature-contract'\nversion = '0.1.0'\n[features]\nextra = []\n",
    );
    repo.write(
        "libs/feature-contract/src/lib.rs",
        "#[cfg(feature = \"extra\")] pub fn extra() {}\n",
    );
    for (name, features) in [("a-enables", ", features = ['extra']"), ("b-needs", "")] {
        repo.write(
            &format!("packages/{name}/Cargo.toml"),
            &format!(
                "[package]\nname = '{name}'\nversion = '0.1.0'\n\
                 [dependencies]\nfeature-contract = {{ path = '../../libs/feature-contract'{features} }}\n"
            ),
        );
        repo.write(
            &format!("packages/{name}/src/main.rs"),
            "fn main() { feature_contract::extra(); }\n",
        );
    }
    repo.write(
        "packages/z-valid/Cargo.toml",
        "[package]\nname = 'z-valid'\nversion = '0.1.0'\n",
    );
    repo.write("packages/z-valid/src/main.rs", "fn main() {}\n");
    repo.write(
        "packages/z-valid/build.rs",
        r#"fn main() {
    let jobs = std::env::var("NUM_JOBS").unwrap();
    assert_eq!(jobs, "1", "check-packages ignored CARGO_BUILD_JOBS");
    std::fs::write("checked-jobs", jobs).unwrap();
}
"#,
    );
    let output = check_packages(&repo);
    let report = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "feature dependency was masked");
    assert!(errors.contains("could not compile `b-needs`"), "{errors}");
    assert!(
        !errors.contains("could not compile `a-enables`"),
        "{errors}"
    );
    assert!(
        report.contains("Package checks: 4 crates FAILED"),
        "{report}"
    );
    assert!(
        errors.contains("check-packages: failed: b-needs"),
        "{errors}"
    );
    assert_eq!(
        std::fs::read_to_string(repo.dir.join("packages/z-valid/checked-jobs")).unwrap(),
        "1",
        "checks after the failing package must still run"
    );
}

/// `shared` reaches `app` directly with a feature and through `middle` without one, while `plain`
/// needs `middle` without it. One Cargo call for all of them gave `app` two builds of `shared`.
#[test]
fn packages_that_need_different_features_never_mix_builds() {
    let repo = Repo::new("test/mixed", "mixed");
    repo.write(
        "Cargo.toml",
        "[workspace]\nresolver = '2'\nmembers = ['libs/*', 'packages/*']\n",
    );
    let package =
        |name: &str, rest: &str| format!("[package]\nname = '{name}'\nversion = '0.1.0'\n{rest}\n");
    repo.write(
        "libs/shared/Cargo.toml",
        &package("shared", "[features]\nextra = []"),
    );
    repo.write("libs/shared/src/lib.rs", "pub struct Value;\n");
    repo.write(
        "libs/middle/Cargo.toml",
        &package("middle", "[dependencies]\nshared = { path = '../shared' }"),
    );
    repo.write(
        "libs/middle/src/lib.rs",
        "pub fn value() -> shared::Value { shared::Value }\n",
    );
    repo.write(
        "packages/app/Cargo.toml",
        &package(
            "app",
            "[dependencies]\nmiddle = { path = '../../libs/middle' }\n\
             shared = { path = '../../libs/shared', features = ['extra'] }",
        ),
    );
    repo.write(
        "packages/app/src/main.rs",
        "fn main() { let _: shared::Value = middle::value(); }\n",
    );
    repo.write(
        "packages/plain/Cargo.toml",
        &package(
            "plain",
            "[dependencies]\nmiddle = { path = '../../libs/middle' }",
        ),
    );
    repo.write(
        "packages/plain/src/main.rs",
        "fn main() { middle::value(); }\n",
    );

    let output = check_packages(&repo);
    assert!(output.status.success(), "{output:?}");
}

fn nextest_checkout() -> Repo {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new("main", "selectors");
    repo.write(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['lens']\n",
    );
    repo.write(
        "lens/Cargo.toml",
        "[package]\nname='lens'\nversion='0.1.0'\n",
    );
    repo.write(
        "lens/src/lib.rs",
        "#[test] fn pick(){}\n#[test] fn pick_also(){}\n",
    );
    repo.write(
        "Cargo.lock",
        "version = 4\n[[package]]\nname='lens'\nversion='0.1.0'\n",
    );
    for (name, text) in [
        ("run", "#!/bin/sh\nshift 2\nexec \"$@\"\n"),
        (
            "sandbox",
            r#"#!/bin/sh
echo "$*" >> .target/calls
case " $* " in
    *" nextest list "*) echo '{}';;
    *" --no-tests fail "*" -- --exact missing ") exit 4;;
esac
"#,
        ),
    ] {
        let path = format!("tools/scripts/dev/{name}");
        repo.write(&path, text);
        std::fs::set_permissions(repo.dir.join(path), std::fs::Permissions::from_mode(0o755))
            .unwrap();
    }

    repo.write(".target/logs/test-crates.log", "Starting 0 tests");
    repo
}

#[test]
fn exact_filters_reach_list_and_run_and_zero_is_an_error() {
    let repo = nextest_checkout();
    let run = |case: &str| {
        Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
            .args(["test-crates", "-p", "lens", "--", "--exact", case])
            .env("CARGO_TARGET_DIR", ".target")
            .current_dir(&repo.dir)
            .output()
            .unwrap()
    };
    let ok = run("pick");
    assert!(ok.status.success(), "{ok:?}");
    let calls = std::fs::read_to_string(repo.dir.join(".target/calls")).unwrap();
    assert_eq!(
        calls.lines().count(),
        2,
        "malformed inventory must run: {calls}"
    );
    for line in calls.lines() {
        assert!(
            line.ends_with(" -- --exact pick"),
            "substring pick also selects pick_also: {line}"
        );
    }

    assert!(
        !String::from_utf8_lossy(&ok.stderr).contains("no tests matched"),
        "read stale log"
    );
    assert!(!run("missing").status.success());
}
