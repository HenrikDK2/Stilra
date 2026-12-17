//! Building once, then running each planned case behind its catalog check.

use super::plan::{Row, authorized, passed};
use crate::common::{Result, json::Json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

const SANDBOX: &str = "tools/scripts/dev/sandbox";
const FLAGS: [&str; 4] = ["--", "--exact", "--nocapture", "--test-threads=1"];

/// How commands run: the real one spawns processes, tests substitute their own.
pub trait Runner {
    /// A build step that must succeed.
    fn build(&mut self, command: &[String]) -> Result<()>;
    /// Run one test command logging to `log`; true when it passed strictly.
    fn run(&mut self, command: &[String], log: &Path) -> bool;
    /// Stems of the logs that reported `journey-skip: `.
    fn skipped(&self) -> &[String];
}

#[derive(Default)]
pub struct Process {
    skipped: Vec<String>,
}

fn spawn(command: &[String]) -> Command {
    let mut process = Command::new(&command[0]);
    process.args(&command[1..]).env("JOURNEY_GPU", "cpu");

    process
}

impl Runner for Process {
    fn build(&mut self, command: &[String]) -> Result<()> {
        let status = spawn(command)
            .status()
            .map_err(|e| format!("{}: {e}", command[0]))?;

        if status.success() {
            Ok(())
        } else {
            Err(format!("{} failed: {status}", command.join(" ")))
        }
    }

    fn run(&mut self, command: &[String], log: &Path) -> bool {
        let start = Instant::now();
        let code = std::fs::File::create(log).ok().and_then(|out| {
            let err = out.try_clone().ok()?;

            spawn(command)
                .stdin(Stdio::null())
                .stdout(out)
                .stderr(err)
                .status()
                .ok()
        });
        let output = std::fs::read(log)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let stem = log
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        print!("{output}");
        println!("{stem}: {:.2}s", start.elapsed().as_secs_f64());

        if output.contains("journey-skip: ") {
            self.skipped.push(stem);
        }

        passed(code.and_then(|s| s.code()).unwrap_or(-1), &output)
    }

    fn skipped(&self) -> &[String] {
        &self.skipped
    }
}

pub fn first_icd() -> Result<PathBuf> {
    let mesa = std::env::var("WM_APPS_MESA").map_err(|_| "WM_APPS_MESA is not set".to_owned())?;
    let dir = Path::new(&mesa).join("share/vulkan/icd.d");
    let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("lvp_icd") && name.ends_with(".json")
        })
        .collect();
    found.sort_unstable();

    found
        .into_iter()
        .next()
        .ok_or_else(|| format!("no lvp_icd*.json in {}", dir.display()))
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// The compiled journey catalog of one test target, empty when its run failed.
fn catalog(
    runner: &mut dyn Runner,
    root: &Path,
    base: &[String],
    test: &[String],
    prefix: &str,
    log: &Path,
) -> Result<Vec<Json>> {
    let temp = root
        .join(".target")
        .join(format!("catalog-{}", std::process::id()));
    std::fs::create_dir_all(&temp).map_err(|e| format!("{}: {e}", temp.display()))?;
    let path = temp.join("catalog.jsonl");
    let inside = Path::new("/workspace").join(path.strip_prefix(root).unwrap_or(&path));
    let mut command = base.to_vec();
    command.push(format!("STILRA_JOURNEY_CATALOG={}", inside.display()));
    command.extend_from_slice(test);
    command.push(format!("{prefix}journey_catalog"));
    command.extend(words(&FLAGS));
    let rows = if runner.run(&command, log) {
        std::fs::read_to_string(&path)
            .map_err(|e| format!("{}: {e}", path.display()))
            .and_then(|text| text.lines().map(Json::parse).collect::<Result<Vec<_>>>())
    } else {
        Ok(Vec::new())
    };
    let _ = std::fs::remove_dir_all(&temp);

    rows
}

pub fn execute(
    runner: &mut dyn Runner,
    root: &Path,
    plan: &[Row],
    logs: &Path,
    driver: &Path,
    jobs: usize,
) -> Result<()> {
    std::fs::create_dir_all(logs).map_err(|e| format!("{}: {e}", logs.display()))?;
    std::fs::create_dir_all(root.join(".target")).map_err(|e| format!(".target: {e}"))?;
    let mut base = words(&[SANDBOX, "env"]);
    base.extend([
        format!("VK_DRIVER_FILES={}", driver.display()),
        "CARGO_INCREMENTAL=0".into(),
        format!("CARGO_BUILD_JOBS={jobs}"),
    ]);
    let mut build = base.clone();
    build.extend(words(&[
        "cargo",
        "flow-build",
        "--locked",
        "-p",
        "stilra-image-viewer",
        "-p",
        "stilra-files",
    ]));
    runner.build(&build)?;
    let mut catalogs: BTreeMap<(String, String), Vec<Json>> = BTreeMap::new();
    let mut failed = Vec::new();
    // One shared -p set gives every invocation the same feature unification, so
    // shared crates such as stilra-wm compile once per job, not once per package.
    let packages: std::collections::BTreeSet<&str> =
        plan.iter().map(|row| row.1.as_str()).collect();

    for (case, package, target) in plan {
        let mut test = words(&["cargo", "flow-test", "--locked"]);

        for selected in &packages {
            test.extend(words(&["-p", selected]));
        }

        // `journeys/<module>` is a module of the `journeys` test binary: its test names are
        // prefixed with the module path.
        let (binary, prefix) = match target.split_once('/') {
            Some((binary, module)) => (binary, format!("{module}::")),
            None => (target.as_str(), String::new()),
        };
        test.extend(words(&["--test", binary]));
        let key = (package.clone(), target.clone());

        if !catalogs.contains_key(&key) {
            let log = logs.join(format!(
                "{package}-{}-catalog.log",
                target.replace('/', "-")
            ));
            let rows = catalog(runner, root, &base, &test, &prefix, &log)?;
            catalogs.insert(key.clone(), rows);
        }

        if !authorized(&catalogs[&key], case) {
            println!("{case}: missing, duplicate, full-only or invalid catalog");
            failed.push(case.clone());
            continue;
        }

        let mut command = base.clone();
        command.extend_from_slice(&test);
        command.push(format!("{prefix}{case}"));
        command.extend(words(&FLAGS));

        if !runner.run(&command, &logs.join(format!("{case}.log"))) {
            failed.push(case.clone());
        }
    }

    let skipped = runner.skipped();
    println!(
        "smoke: {} passed, {} skipped, {} failed",
        plan.len() - failed.len(),
        skipped.len(),
        failed.len()
    );

    if failed.is_empty() {
        return Ok(());
    }

    let note = if skipped.is_empty() {
        String::new()
    } else {
        format!(" (skipped, not passed: {})", skipped.join(", "))
    };

    Err(format!(
        "Failed desktop smoke cases: {}{note}",
        failed.join(", ")
    ))
}
