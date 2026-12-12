//! Refresh RustSec in CI independently of changes to the dependency register.
use crate::common::{finish, process};
use std::process::ExitCode;

pub fn run(args: &[String]) -> ExitCode {
    let mut audit = vec!["audit", "--file", "Cargo.lock"];

    match args {
        [] => {}
        [flag] if flag == "--no-fetch" => audit.push("--no-fetch"),
        _ => return finish(Err("usage: check-advisories [--no-fetch]".into())),
    }

    finish(process::passes("cargo-audit", &audit).and_then(|passed| {
        passed
            .then_some(())
            .ok_or_else(|| "cargo audit failed".to_string())
    }))
}
