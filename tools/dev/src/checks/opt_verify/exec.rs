//! Running one step with switches on, classifying it, bisecting a failure and the verdict line.

use crate::common::{Result, shlex};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

pub type Env = BTreeMap<String, String>;

/// Lavapipe shipped in the Claude cloud image, for hosts with neither Nix nor the native package set.
pub const CLOUD_IMAGE_ICDS: [&str; 1] = ["/opt/lavapipe/lvp_icd.json"];

/// Smallest failing subset by halving; `fails(subset)` reruns the failing case.
pub fn bisect(fails: &mut dyn FnMut(&[String]) -> bool, names: &[String]) -> Vec<String> {
    let mut names = names.to_vec();

    while names.len() > 1 {
        let (first, second) = names.split_at(names.len() / 2);

        if fails(first) {
            names = first.to_vec();
        } else if fails(second) {
            names = second.to_vec();
        } else {
            break; // the failure needs switches from both halves
        }
    }

    names
}

/// The lavapipe ICD manifest: Nix shell (WM_APPS_MESA), native cloud env (VK_ADD_DRIVER_FILES)
/// or the cloud image.
pub fn lavapipe_manifest(env: &Env, cloud_image: &[&str]) -> Option<String> {
    let mut found: Vec<PathBuf> = Vec::new();

    if let Some(mesa) = env.get("WM_APPS_MESA").filter(|m| !m.is_empty()) {
        let dir = Path::new(mesa).join("share/vulkan/icd.d");
        let mut listed: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                name.starts_with("lvp_icd") && name.ends_with(".json")
            })
            .collect();
        listed.sort_unstable();
        found.extend(listed);
    }

    let added = env.get("VK_ADD_DRIVER_FILES").map_or("", String::as_str);
    found.extend(
        added
            .split(':')
            .filter(|p| p.contains("lvp_icd"))
            .map(PathBuf::from),
    );
    found.extend(
        cloud_image
            .iter()
            .map(PathBuf::from)
            .filter(|p| p.is_file()),
    );

    found.first().map(|p| p.to_string_lossy().into_owned())
}

/// The Vulkan environment wm-pixels demands (CI sets the same), derived where unset.
pub fn pixel_env(env: &Env, cloud_image: &[&str]) -> Env {
    let mut env = env.clone();
    env.insert("VK_LOADER_LAYERS_DISABLE".into(), "*".into());

    if env.get("VK_DRIVER_FILES").is_none_or(String::is_empty)
        && let Some(icd) = lavapipe_manifest(&env, cloud_image)
    {
        env.insert("VK_DRIVER_FILES".into(), icd);
    }

    env
}

/// The ICD the wm-pixels steps load (software lavapipe is simulated, not GPU evidence).
pub fn vulkan_driver(env: &Env) -> String {
    match pixel_env(env, &CLOUD_IMAGE_ICDS)
        .get("VK_DRIVER_FILES")
        .filter(|d| !d.is_empty())
    {
        None => "none (loader default)".into(),
        Some(driver) if driver.contains("lvp_icd") => format!("{driver} (lavapipe, simulated)"),
        Some(driver) => driver.clone(),
    }
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A fresh path `<dir>/<prefix><unique>` that does not exist yet.
fn unique(dir: &Path, prefix: &str, suffix: &str) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);

    dir.join(format!("{prefix}{}-{n}{suffix}", std::process::id()))
}

/// A new private directory below the system temp root.
pub fn make_dir(prefix: &str, parent: Option<&Path>) -> Result<PathBuf> {
    let base = parent.map_or_else(std::env::temp_dir, Path::to_path_buf);
    let path = unique(&base, prefix, "");
    std::fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;

    Ok(path)
}

/// Run `command` from the repository root with `names` on (both branches compared); the
/// result is whether it passed and its log path.
pub fn run(command: &[String], names: &[String], workdir: &Path) -> (bool, String) {
    let spec = names.join(",");
    let mut env: Env = std::env::vars().collect();
    env.insert("STILRA_OPT".into(), spec.clone());
    env.insert("STILRA_OPT_VERIFY".into(), spec);
    let mut command = command.to_vec();

    if command.last().is_some_and(|c| c == "PIXEL_DIR") {
        // wm-pixels needs a fresh folder per run
        let pixels = make_dir("pixels-", Some(workdir)).unwrap_or_default();
        command.pop();
        command.push(format!("{}/pixels", pixels.display()));
        env = pixel_env(&env, &CLOUD_IMAGE_ICDS);
    }

    let log = unique(workdir, "run-", ".log");
    let passed = std::fs::File::create(&log).ok().and_then(|out| {
        let err = out.try_clone().ok()?;
        let (program, args) = command.split_first()?;

        Command::new(program)
            .args(args)
            .current_dir(crate::common::repo::root())
            .env_clear()
            .envs(&env)
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .status()
            .ok()
            .map(|s| s.success())
    });

    (passed.unwrap_or(false), log.to_string_lossy().into_owned())
}

/// One classified step: status PASS, PRE-EXISTING (also fails with every switch off), FLAKY
/// (passed on rerun) or FAIL (culprit from bisection); `all_off` is None when the all-off
/// baseline did not run.
#[derive(Debug, PartialEq)]
pub struct Outcome {
    pub status: &'static str,
    pub log: String,
    pub culprit: Vec<String>,
    pub all_off: Option<bool>,
}

pub fn check(run: &mut dyn FnMut(&[String]) -> (bool, String), names: &[String]) -> Outcome {
    let (ok, log) = run(names);
    let done = |status, culprit, all_off| Outcome {
        status,
        log: log.clone(),
        culprit,
        all_off,
    };

    if ok {
        return done("PASS", vec![], None);
    }

    if !run(&[]).0 {
        return done("PRE-EXISTING", vec![], Some(false));
    }

    if run(names).0 {
        return done("FLAKY", vec![], Some(true));
    }

    let culprit = bisect(&mut |subset| !run(subset).0, names);

    done("FAIL", culprit, Some(true))
}

/// One verdict line and the exit code; failed items name the step and its log.
pub fn verdict(failed: &[String], warnings: &[String], gates: &[String]) -> (u8, String) {
    if let Some(first) = failed.first() {
        let more = if failed.len() > 1 {
            format!(" (+{} more)", failed.len() - 1)
        } else {
            String::new()
        };

        return (1, format!("opt-verify verdict: FAIL, {first}{more}"));
    }

    if !gates.is_empty() {
        return (
            0,
            format!(
                "opt-verify verdict: NEEDS MEASUREMENT, {} (opt! gate only, no opt_pick! branch to compare)",
                gates.join(", ")
            ),
        );
    }

    if !warnings.is_empty() {
        return (
            0,
            format!("opt-verify verdict: WARN, exit 0; {}", warnings.join("; ")),
        );
    }

    (0, "opt-verify verdict: PASS".into())
}

/// Text for one non-passing step: the step, why, and its log path.
pub fn describe(command: &[String], status: &str, culprit: &[String], log: &str) -> String {
    let why = if status == "FLAKY" {
        "failed once, passed on rerun".to_owned()
    } else if culprit.len() == 1 {
        format!("culprit {}", culprit.join(","))
    } else {
        "no single culprit, needs several switches".to_owned()
    };

    format!("{} ({why}), log {log}", shlex::join(command))
}
