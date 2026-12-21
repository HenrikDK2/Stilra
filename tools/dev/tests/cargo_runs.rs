//! Real Cargo checks retain feature isolation and caller resource limits.
mod support;

use std::process::{Command, Output};
use support::Repo;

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
