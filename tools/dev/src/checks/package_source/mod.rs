//! Check real Nix source/derivation identities and each isolated Cargo graph.

mod assertions;
mod cases;
mod evaluate;
mod fixtures;
mod graphs;
mod timing;

#[cfg(test)]
mod tests;

pub use timing::PACKAGES;

use crate::common::json::Json;
use crate::common::{Result, finish, repo};
use assertions::check_identities;
use cases::create_cases;
use evaluate::evaluate_identities;
use fixtures::{Case, Opt};
use graphs::check_graphs;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use timing::phase;

/// Cargo environment of the graph checks: a private home and the evaluated compiler.
pub struct Env {
    pub cargo_home: PathBuf,
    pub rustc: String,
}

/// Run `args[0]` with its arguments; the error carries stderr, the value is stdout.
pub fn run(args: &[&str], cwd: Option<&Path>, env: Option<&Env>) -> Result<String> {
    let mut command = Command::new(args[0]);
    command.args(&args[1..]).stdin(Stdio::null());

    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }

    if let Some(env) = env {
        command
            .env("CARGO_HOME", &env.cargo_home)
            .env("RUSTC", &env.rustc)
            .env_remove("RUSTC_WRAPPER")
            .env_remove("RUSTC_WORKSPACE_WRAPPER");
    }

    let output = command
        .output()
        .map_err(|e| format!("{} failed: {e}", args[0]))?;

    if !output.status.success() {
        let code = output.status.code().unwrap_or(-1);
        return Err(format!(
            "{} failed ({code}):\n{}",
            args[0],
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Copy every tracked and unignored file, symlinks included, so Nix sees the working tree.
fn snapshot_repository(root: &Path, destination: &Path) -> Result<()> {
    let listing = run(
        &[
            "git",
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        Some(root),
        None,
    )?;
    let names: std::collections::BTreeSet<&str> = listing
        .split('\0')
        .filter(|name| !name.is_empty())
        .collect();

    for relative in names {
        let source = root.join(relative);
        let link = fs::read_link(&source);

        // An initialized or empty harness checkout is a gitlink, never package source.
        if link.is_err() && (!source.exists() || (relative == ".agent-harness" && source.is_dir()))
        {
            continue;
        }

        let target = destination.join(relative);
        let made =
            fs::create_dir_all(target.parent().unwrap_or(destination)).and_then(|()| match link {
                Ok(link) => std::os::unix::fs::symlink(link, &target),
                Err(_) => fs::copy(&source, &target).map(drop),
            });
        made.map_err(|e| format!("snapshot {relative}: {e}"))?;
    }

    Ok(())
}

fn nix_options(options: &[(&str, Opt)]) -> String {
    let quote = |text: &str| Json::Str(text.into()).write();

    options
        .iter()
        .map(|(key, value)| match value {
            Opt::Bool(flag) => format!("{key} = {flag};"),
            Opt::Str(text) => format!("{key} = {};", quote(text)),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The Nix program that evaluates `suffix` over one `inspect` call per case.
fn expression(root: &Path, cases: &[&Case], suffix: &str) -> String {
    let quote = |text: &str| Json::Str(text.into()).write();
    let arguments: Vec<String> = cases
        .iter()
        .map(|case| {
            let fields = nix_options(&case.options);
            let dir = quote(&case.dir.display().to_string());
            format!(
                "{} = inspect {{ root = /. + {dir}; {fields} }};",
                quote(&case.name)
            )
        })
        .collect();
    let (root, flake) = (
        quote(&root.display().to_string()),
        quote(&format!("path:{}", root.display())),
    );

    format!(
        "let root = /. + {root}; flake = builtins.getFlake {flake}; \
         pkgs = import flake.inputs.nixpkgs {{ system = \"x86_64-linux\"; config.allowUnfree = true; }}; \
         baseRust = (flake.inputs.rust-overlay.lib.mkRustBin {{}} pkgs)\
           .fromRustupToolchainFile (root + \"/nix/rust-toolchain-release.toml\"); \
         inspect = args: import (root + \"/nix/tests/package-source.nix\") ({{ inherit pkgs baseRust; }} // args); \
         cases = {{ {} }}; in {suffix}",
        arguments.join(" ")
    )
}

struct Options {
    identities_only: bool,
    report: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Options> {
    let mut options = Options {
        identities_only: false,
        report: None,
    };
    let mut args = args.iter();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--identities-only" => options.identities_only = true,
            "--identity-report" => {
                options.report = Some(
                    args.next()
                        .map(PathBuf::from)
                        .ok_or("--identity-report needs a PATH")?,
                );
            }
            other => match other.strip_prefix("--identity-report=") {
                Some(path) => options.report = Some(PathBuf::from(path)),
                None => {
                    return Err(format!(
                        "usage: package-source [--identities-only] [--identity-report PATH] (got {other})"
                    ));
                }
            },
        }
    }

    Ok(options)
}

/// A scratch directory removed when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn source_checks(options: &Options) -> Result<()> {
    let root = repo::root();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "stilra-package-source-{}-{nanos}",
        std::process::id()
    )));
    fs::create_dir_all(&scratch.0).map_err(|e| format!("{}: {e}", scratch.0.display()))?;
    let (temporary, base) = (scratch.0.as_path(), scratch.0.join("baseline"));
    phase("snapshot", "all", || snapshot_repository(root, &base))?;
    let cases = phase("cases", "all", || {
        create_cases(&base, temporary).map_err(|e| format!("fixtures: {e}"))
    })?;
    let results = phase("identity-evaluation", "all", || {
        evaluate_identities(&base, &cases)
    })?;
    phase("identity-assertions", "all", || check_identities(&results))?;

    if let Some(report) = &options.report {
        let body = Json::Obj(vec![
            ("scope".into(), Json::Str("identities-only".into())),
            ("results".into(), results.clone()),
        ]);
        fs::write(report, format!("{}\n", body.write()))
            .map_err(|e| format!("{}: {e}", report.display()))?;
    }

    if !options.identities_only {
        let baseline: Vec<&Case> = cases
            .iter()
            .filter(|case| case.name == "baseline")
            .collect();
        let tools = expression(&base, &baseline, "cases.baseline.tools");
        phase("tool-realization", "all", || {
            run(
                &["nix", "build", "--impure", "--no-link", "--expr", &tools],
                None,
                None,
            )
            .map(drop)
        })?;
        phase("cargo-graphs", "all", || {
            check_graphs(results.get("baseline").get("value"), temporary)
        })?;
    }

    println!("Nix component source checks passed");

    Ok(())
}

pub fn run_command(args: &[String]) -> ExitCode {
    finish(
        parse(args).and_then(|options| phase("source-checks", "all", || source_checks(&options))),
    )
}
