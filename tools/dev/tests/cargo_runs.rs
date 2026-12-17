//! Real Cargo checks retain feature isolation and caller resource limits.
mod support;

use std::process::Command;
use support::Repo;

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
    let lock = Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(&repo.dir)
        .output()
        .unwrap();
    assert!(lock.status.success(), "{lock:?}");

    let output = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .arg("check-packages")
        .env("CARGO_BUILD_JOBS", "1")
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TARGET_DIR", repo.dir.join(".target"))
        .current_dir(&repo.dir)
        .output()
        .unwrap();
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
    assert_eq!(
        std::fs::read_to_string(repo.dir.join("packages/z-valid/checked-jobs")).unwrap(),
        "1",
        "checks after the failing package must still run"
    );
}
