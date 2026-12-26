//! Repeated warm edits and optional cold builds. All cargo work lives in a locked copy.
mod edit;
mod report;

use crate::{Outcome, cargo, mutate, root, sayln, spawn, timing};
use edit::Edit;
use report::Report;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

const USAGE: &str = "just iteration [--crates NAME,... | --body FILE:FUNCTION] [--runs N]
              [--cold] [--tests] [--all-tests] [--lint]
Default: shift lines in stilra-scale's factor, three runs per step. See docs/development/iteration.md.";

#[derive(Default)]
struct Options {
    probes: Vec<String>,
    runs: usize,
    cold: bool,
    tests: bool,
    all: bool,
    lint: bool,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        runs: 3,
        ..Options::default()
    };
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or_else(|| format!("{word} needs a value"));
        match word.as_str() {
            "--runs" => {
                options.runs = value()?
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("expected --runs N with N positive")?
            }
            "--crates" => {
                for name in value()?.split(',') {
                    if name.is_empty() || name.contains(':') {
                        return Err("expected --crates NAME,...".into());
                    }

                    options.probes.push(name.to_owned());
                }
            }
            "--body" => {
                let spec = value()?;
                if !spec.contains(':') {
                    return Err("expected --body FILE:FUNCTION".into());
                }

                options.probes.push(spec.clone());
            }
            "--cold" => options.cold = true,
            "--tests" => options.tests = true,
            "--all-tests" | "--everything" => options.all = true,
            "--lint" => options.lint = true,
            _ => return Err(format!("unknown argument {word}\n{USAGE}")),
        }
    }

    if options.probes.is_empty() {
        options
            .probes
            .push("libs/platform/scale/src/lib.rs:factor".into());
    }
    Ok(options)
}

struct Bench {
    root: PathBuf,
    copy: PathBuf,
    files: std::collections::BTreeSet<String>,
    _lock: fs::File,
}

impl Bench {
    fn open() -> Result<Self, String> {
        let root = root()?;
        let folder = root.join("target/iteration");
        let copy = folder.join("tree");
        let error = |e: std::io::Error| format!("{}: {e}", folder.display());
        fs::create_dir_all(&copy).map_err(error)?;
        let lock = fs::File::create(folder.join("lock")).map_err(error)?;
        lock.lock().map_err(error)?;
        mutate::own_root(&copy)?;
        let files = mutate::listed(&root)?;
        mutate::sync(&root, &copy, &files)?;
        Ok(Self {
            root,
            copy,
            files,
            _lock: lock,
        })
    }

    fn run(&self, label: &str, command: &mut Command) -> Result<(f64, String), String> {
        let log = spawn::log_path(&self.root, &format!("iteration-{label}"))?;
        command
            .current_dir(&self.copy)
            .env("CARGO_TARGET_DIR", self.copy.join(".target"))
            .env_remove("KIT_ROOT")
            .env_remove("KIT_REPORT")
            .env_remove("CARGO_BUILD_BUILD_DIR");
        let start = Instant::now();
        let (code, text) = spawn::logged(command, &log)?;
        if code != 0 {
            return Err(format!(
                "{label} failed ({code}), {}\n{}",
                log.display(),
                spawn::tail(&text, 30)
            ));
        }
        Ok((start.elapsed().as_secs_f64(), text))
    }

    fn edits(&self, options: &Options, edit: &Edit, report: &mut Report) -> Result<(), String> {
        let package = &edit.package;
        let mut steps = vec![
            (
                "check",
                ["cargo", "check", "--locked", "--all-targets", "-p", package]
                    .map(String::from)
                    .to_vec(),
            ),
            (
                "own-tests",
                cargo::nextest(std::slice::from_ref(package), &["--no-run"], None),
            ),
        ];
        if options.all {
            steps.push((
                "all-tests",
                cargo::given(&["--workspace".into(), "--no-run".into()]),
            ));
        }

        if options.lint {
            steps.push((
                "lint",
                [
                    "cargo",
                    "clippy",
                    "--locked",
                    "--all-targets",
                    "-p",
                    package,
                ]
                .map(String::from)
                .to_vec(),
            ));
        }

        for (step, words) in steps {
            let mut command = Command::new(&words[0]);
            command.args(&words[1..]);
            let (warm, runs) =
                edit.measure(options.runs, || self.run(step, &mut command).map(|r| r.0))?;
            report.row(&format!("{package} {step}"), Some(warm), &runs);
        }
        Ok(())
    }

    fn cold(&self, report: &mut Report) -> Result<(), String> {
        // One new Cargo target, even after an interrupted run. Keep the timing report only.
        let folder = self
            .root
            .join(format!("target/iteration/cold-{}", std::process::id()));
        fs::create_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let words = cargo::given(&["--workspace".into(), "--no-run".into(), "--timings".into()]);
        let mut command = Command::new(&words[0]);
        command.args(&words[1..]).arg("--target-dir").arg(&folder);
        let run = self.run("cold", &mut command).and_then(|(seconds, _)| {
            fs::copy(
                folder.join("cargo-timings/cargo-timing.html"),
                self.root.join("target/iteration/cold.html"),
            )
            .map_err(|e| format!("cold Cargo timings: {e}"))?;
            report.row("cold workspace test build", None, &[seconds]);
            Ok(())
        });
        fs::remove_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        run
    }
}

pub fn main(args: &[String], out: &mut String) -> Outcome {
    if matches!(args, [flag] if flag == "--help" || flag == "-h") {
        sayln!(out, "{USAGE}");
        return Ok(0);
    }

    let options = options(args)?;
    let bench = Bench::open()?;
    let mut report = Report::new(&bench.root, args)?;
    let mut packages = Vec::new();
    if options.cold {
        bench.cold(&mut report)?;
    }

    for spec in &options.probes {
        let edit = Edit::open(&bench.copy, &bench.files, spec)?;
        report.note("edit", &format!("{spec} ({})", edit.source));
        bench.edits(&options, &edit, &mut report)?;
        packages.push(edit.package);
    }

    if options.tests {
        bench.tests(&packages, options.runs, &mut report)?;
    }

    report.finish(&bench.root, out)?;
    Ok(0)
}

impl Bench {
    fn tests(&self, packages: &[String], runs: usize, report: &mut Report) -> Result<(), String> {
        let filter = packages
            .iter()
            .map(|name| format!("rdeps(={name})"))
            .collect::<Vec<_>>()
            .join(" | ");
        let mut args = vec!["--workspace".into(), "-E".into(), filter];
        args.push("--no-run".into());
        let build = cargo::given(&args);
        let mut warm = crate::slowest::sandboxed(&self.copy, crate::slowest::BUILD, &[], &build);
        let warm = self.run("test-build", &mut warm)?.0;

        args.pop();
        args.extend(["--no-fail-fast", "--retries", "0"].map(String::from));
        let nextest = cargo::given(&args);
        let mut command = crate::slowest::sandboxed(&self.copy, r#"exec "$@""#, &[], &nextest);

        let mut wall = Vec::new();
        let mut longest = std::collections::BTreeMap::new();
        for _ in 0..runs {
            let (seconds, text) = self.run("tests", &mut command)?;
            let mut times = std::collections::BTreeMap::new();
            timing::record(&mut times, &text);
            if times.is_empty() {
                return Err("no timed tests in iteration-tests.log".into());
            }

            for (name, took) in times {
                let slot = longest.entry(name).or_insert(took);
                *slot = slot.max(took);
            }

            wall.push(seconds);
        }

        report.row("affected tests", Some(warm), &wall);
        for (name, took) in timing::ranked(&longest).into_iter().take(10) {
            report.note("slowest", &format!("{name} {took:.3}s"));
        }
        Ok(())
    }
}
