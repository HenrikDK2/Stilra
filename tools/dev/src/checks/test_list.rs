//! The list of all tests against what the repository says about them.
//!
//! A test that the suite does not know never runs, and nothing says so. Two ways lead there: a
//! `#[test]` function that no test program compiles in, and a CI filter that names a moved test.
//!
//! The list comes from `cargo nextest list` with the arguments of `test-crates`, so the gate runs
//! this after its tests, when everything is built.

mod ci_filters;
mod sources;

use crate::common::json::Json;
use crate::common::{Result, finish};
use crate::ops::list_tests;
use std::process::ExitCode;

/// One test and the program it is in.
struct Test {
    package: String,
    binary_id: String,
    binary: String,
    kind: String,
    name: String,
    ignored: bool,
}

fn tests(list: &Json) -> Result<Vec<Test>> {
    let mut tests = Vec::new();

    for (binary_id, suite) in list.get("rust-suites").fields() {
        let text = |key: &str| suite.get(key).as_str().unwrap_or_default().to_owned();

        for (name, case) in suite.get("testcases").fields() {
            tests.push(Test {
                package: text("package-name"),
                binary_id: binary_id.clone(),
                binary: text("binary-name"),
                kind: text("kind"),
                name: name.clone(),
                ignored: case.get("ignored").as_bool() == Some(true),
            });
        }
    }

    if tests.is_empty() {
        return Err("nextest lists no test".into());
    }

    Ok(tests)
}

fn check() -> Result<()> {
    let tests = tests(&list_tests()?)?;
    let mut found = sources::check(&tests)?;
    found.extend(ci_filters::check(&tests)?);

    if found.is_empty() {
        println!("check-test-list: ok ({} tests)", tests.len());
        return Ok(());
    }

    Err(format!(
        "tests that never run (docs/development/testing.md):\n  {}",
        found.join("\n  ")
    ))
}

pub fn run(_: &[String]) -> ExitCode {
    finish(check())
}
