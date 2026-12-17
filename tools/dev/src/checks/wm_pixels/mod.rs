//! Run the WM pixel comparison twice under the CI Vulkan environment.
//!
//!   wm-pixels OUTPUT_DIR
//!
//! Needs VK_DRIVER_FILES and VK_LOADER_LAYERS_DISABLE='*'. The output directory must be empty;
//! each run leaves `run-N/<case>/` evidence plus `run-N.log`. Exits 1 on any failure and appends
//! the summary to $GITHUB_STEP_SUMMARY when set.

mod cargo;
mod evidence;
mod png;
#[cfg(test)]
mod tests;

use crate::common::{Result, repo};
use evidence::{Evidence, evidence};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: stilra-dev wm-pixels OUTPUT_DIR";
const CASES: [&str; 26] = [
    "window-capsule",
    "window-wallpaper",
    "window-clipped",
    "window-live",
    "window-gap",
    "window-live-update",
    "reference-overlap",
    "reference-move",
    "blur-full",
    "blur-limited",
    "blur-small",
    "hidden-reveal",
    "hidden-composed",
    "hidden-multiple",
    "removal",
    "reorder",
    "replacement",
    "alpha",
    "region-shape",
    "outline",
    "shift",
    "incoming",
    "blurred-shift",
    "scaled-shift",
    "translucent-outline",
    "inactive-outline",
];

#[derive(Debug)]
pub struct Report {
    pub summary: String,
    pub failures: Vec<String>,
}

/// Python list repr of names: `['a', 'b']`.
fn names_repr(names: &BTreeSet<String>) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();

    format!("[{}]", quoted.join(", "))
}

/// Two runs of `run` into `output/run-1` and `output/run-2`, compared case by case.
pub fn verify(
    output: &Path,
    run: &dyn Fn(&Path) -> Result<()>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Report> {
    std::fs::create_dir_all(output).map_err(|e| format!("{}: {e}", output.display()))?;
    let occupied = std::fs::read_dir(output)
        .map_err(|e| format!("{}: {e}", output.display()))?
        .next()
        .is_some();

    if occupied {
        return Err(format!(
            "output directory must be empty: {}",
            output.display()
        ));
    }

    let driver = env("VK_DRIVER_FILES").is_some_and(|d| !d.is_empty());

    if !driver || env("VK_LOADER_LAYERS_DISABLE").as_deref() != Some("*") {
        return Err("set VK_DRIVER_FILES and VK_LOADER_LAYERS_DISABLE='*'".into());
    }

    let mut failures = Vec::new();
    let mut runs: Vec<BTreeMap<&str, Evidence>> = Vec::new();

    for index in [1, 2] {
        let label = format!("run-{index}");
        let folder = output.join(&label);
        let mut cases = BTreeMap::new();

        if let Err(error) = run(&folder) {
            // A failed run leaves no trustworthy case folders; per-case "missing case
            // directory" lines would only bury the real cause.
            failures.push(format!("{label}: {error}"));
            runs.push(cases);
            continue;
        }

        let present: BTreeSet<String> = std::fs::read_dir(&folder)
            .map_err(|e| format!("{}: {e}", folder.display()))?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !CASES.contains(&n.as_str()))
            .collect();

        if !present.is_empty() {
            failures.push(format!(
                "{label}: unexpected entries {}",
                names_repr(&present)
            ));
        }

        for name in BTreeSet::from(CASES) {
            match evidence(&folder.join(name)) {
                Ok(found) => {
                    cases.insert(name, found);
                }
                Err(error) => failures.push(format!("{label}/{name}: {error}")),
            }
        }

        runs.push(cases);
    }

    let (first, second) = (&runs[0], &runs[1]);
    let common: Vec<&&str> = first.keys().filter(|k| second.contains_key(*k)).collect();
    let unstable: Vec<&&str> = common
        .iter()
        .copied()
        .filter(|n| first[**n] != second[**n])
        .collect();
    failures.extend(
        unstable
            .iter()
            .map(|n| format!("{n}: images or report changed between runs")),
    );
    let status = if failures.is_empty() { "PASS" } else { "FAIL" };
    let total = CASES.len();
    let summary = format!(
        "WM pixel checks **{status}** — valid comparisons {}/{total} and {}/{total}, identical evidence {}/{total}.",
        first.len(),
        second.len(),
        common.len() - unstable.len()
    );

    Ok(Report { summary, failures })
}

pub fn run(args: &[String]) -> ExitCode {
    let [output] = args else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };

    if output.starts_with('-') {
        println!("{USAGE}");
        return if matches!(output.as_str(), "-h" | "--help") {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        };
    }

    let outcome = verify(&repo::resolve(Path::new(output)), &cargo::run, &|k| {
        std::env::var(k).ok()
    });
    let (summary, failed) = match outcome {
        Ok(report) => {
            for failure in &report.failures {
                eprintln!("{failure}");
            }

            (report.summary, !report.failures.is_empty())
        }
        Err(error) => {
            eprintln!("{error}");
            (
                "WM pixel checks **FAIL** — verification incomplete.".to_owned(),
                true,
            )
        }
    };
    println!("{summary}");

    if let Some(path) = std::env::var_os("GITHUB_STEP_SUMMARY")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
    {
        let _ = writeln!(file, "{summary}");
    }

    ExitCode::from(u8::from(failed))
}
