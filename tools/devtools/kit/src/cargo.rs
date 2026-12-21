//! The nextest call of `stilra-dev test-crates`. Other features or profiles would rebuild the
//! workspace, and the next gate would build it back.

/// Only this package has the feature that turns the test switches on.
const FEATURE_PACKAGE: &str = "stilra-sys";

/// Every test runs, whatever fails before it, and once. nextest refuses these with `--no-run`.
pub const RUN: [&str; 5] = ["--no-fail-fast", "--retries", "0", "--no-tests", "pass"];

/// `cargo nextest run` for `crates`, with `extra` (`RUN` or `--no-run`).
pub fn nextest(crates: &[String], extra: &[&str]) -> Vec<String> {
    let mut command: Vec<String> = [
        "cargo",
        "nextest",
        "run",
        "--cargo-profile",
        "dev",
        "--features",
        "stilra-sys/test-switches",
        "--locked",
    ]
    .iter()
    .chain(extra)
    .map(ToString::to_string)
    .collect();
    for name in crates {
        command.extend(["-p".to_string(), name.clone()]);
    }
    if !crates.iter().any(|name| name == FEATURE_PACKAGE) {
        command.extend(["-p", FEATURE_PACKAGE, "-E"].map(str::to_string));
        command.push(format!("not package({FEATURE_PACKAGE})"));
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feature_package_is_selected_but_its_tests_only_when_named() {
        let command = nextest(&["a".into(), "b".into()], &["--no-run"]).join(" ");
        assert!(
            command
                .ends_with("--locked --no-run -p a -p b -p stilra-sys -E not package(stilra-sys)"),
            "{command}"
        );
        let command = nextest(&["stilra-sys".into()], &RUN).join(" ");
        assert!(
            command.ends_with("--no-tests pass -p stilra-sys"),
            "{command}"
        );
    }
}
