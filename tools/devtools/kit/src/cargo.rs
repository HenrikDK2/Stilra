//! The nextest calls that match `stilra-dev test-crates`. Other features or profiles would rebuild the
//! workspace, and the next gate would build it back.

use std::io::Write as _;
use std::process::{Command, Stdio};

/// Read a tool's JSON using the dev shell's Python standard library.
pub fn json_records(source: &[u8], script: &str) -> Result<Vec<u8>, String> {
    let mut child = Command::new("python3")
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("start python3: {error}"))?;
    let written = child
        .stdin
        .take()
        .ok_or("missing JSON input pipe")?
        .write_all(source);
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "parse command JSON: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    written.map_err(|error| error.to_string())?;
    Ok(output.stdout)
}

/// Only this package has the feature that turns the test switches on.
const FEATURE_PACKAGE: &str = "stilra-sys";
/// What every call shares with `test-crates`.
const BUILD: [&str; 8] = [
    "cargo",
    "nextest",
    "run",
    "--cargo-profile",
    "dev",
    "--features",
    "stilra-sys/test-switches",
    "--locked",
];

/// Every test runs, whatever fails before it, and once. nextest refuses these with `--no-run`.
pub const RUN: [&str; 5] = ["--no-fail-fast", "--retries", "0", "--no-tests", "pass"];

/// `cargo nextest run` for `crates`, with `extra` (`RUN` or `--no-run`) and a `filter` on tests.
pub fn nextest(crates: &[String], extra: &[&str], filter: Option<&str>) -> Vec<String> {
    let mut command: Vec<String> = BUILD.iter().chain(extra).map(ToString::to_string).collect();
    for name in crates {
        command.extend(["-p".to_string(), name.clone()]);
    }
    if !crates.iter().any(|name| name == FEATURE_PACKAGE) {
        command.extend(["-p", FEATURE_PACKAGE, "-E"].map(str::to_string));
        let others = format!("not package({FEATURE_PACKAGE})");
        command.push(filter.map_or(others.clone(), |f| format!("({f}) & {others}")));
    } else if let Some(filter) = filter {
        command.extend(["-E", filter].map(str::to_string));
    }
    command
}

/// `cargo nextest run ARGS` as a person writes it, with that feature. A `-p` set gets the
/// feature's package too, and every `-E` filter leaves its tests out: nextest joins filters
/// with "or", so one more filter would select everything instead.
pub fn given(args: &[String]) -> Vec<String> {
    let mut command: Vec<String> = BUILD.map(str::to_string).into();
    let own = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let (own, rest) = args.split_at(own);
    let (mut packages, mut filtered) = (Vec::new(), false);
    let mut before = "";
    let mut kept = Vec::new();
    for arg in own {
        let inline = |names: [&str; 2]| names.iter().find_map(|name| arg.strip_prefix(name));
        let package = match before {
            "-p" | "--package" => Some(arg.as_str()),
            _ if arg == "-p" => None,
            _ => inline(["--package=", "-p"]),
        };
        packages.extend(package);
        let only = |filter: &str| format!("({filter}) & not package({FEATURE_PACKAGE})");
        kept.push(match before {
            "-E" | "--filterset" => {
                filtered = true;
                only(arg)
            }
            _ => match inline(["--filterset=", "-E="]) {
                Some(filter) => {
                    filtered = true;
                    format!("--filterset={}", only(filter))
                }
                None => arg.clone(),
            },
        });
        before = arg;
    }
    if packages.is_empty() || packages.contains(&FEATURE_PACKAGE) {
        command.extend(own.iter().cloned());
    } else {
        command.extend(kept);
        command.extend(["-p", FEATURE_PACKAGE].map(str::to_string));
        if !filtered {
            command.push("-E".to_string());
            command.push(format!("not package({FEATURE_PACKAGE})"));
        }
    }
    command.extend(rest.iter().cloned());
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feature_package_is_selected_but_its_tests_only_when_named() {
        let command = nextest(&["a".into(), "b".into()], &["--no-run"], None).join(" ");
        assert!(
            command
                .ends_with("--locked --no-run -p a -p b -p stilra-sys -E not package(stilra-sys)"),
            "{command}"
        );
        let command = nextest(&["stilra-sys".into()], &RUN, None).join(" ");
        assert!(
            command.ends_with("--no-tests pass -p stilra-sys"),
            "{command}"
        );
    }
    #[test]
    fn given_arguments_keep_their_selection() {
        let given = |line: &str| {
            let args: Vec<String> = line.split(' ').map(str::to_string).collect();
            given(&args)[BUILD.len()..].join(" ")
        };
        let no_sys = "not package(stilra-sys)";
        assert_eq!(
            given("-p a name"),
            format!("-p a name -p stilra-sys -E {no_sys}")
        );
        assert_eq!(
            given("-pa -E test(x) -- --exact"),
            format!("-pa -E (test(x)) & {no_sys} -p stilra-sys -- --exact")
        );
        assert_eq!(
            given("--package=a --filterset=test(x)"),
            format!("--package=a --filterset=(test(x)) & {no_sys} -p stilra-sys")
        );
        for whole in ["--workspace", "-p stilra-sys -E test(x)", "name"] {
            assert_eq!(given(whole), whole);
        }
    }
}
