//! Build the bench binaries once and snapshot them for a report (port of bench_build.py).

use super::report::file_sha256;
use crate::common::{Result, cargo, git};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const SNAPSHOT_BINARIES: [&str; 3] = ["wm", "wm-bench", "wallpaper"];
pub const FLOW_CLIENT: &str = "examples/flow-client";
pub const PORTAL_FRONTEND: &str = "examples/portal-frontend";
pub const WALLPAPER_KERNELS: &str = "examples/wallpaper-kernels";
pub const MPRIS_EVENTS: &str = "examples/mpris-events";
/// Component clients of the `components` area, by scenario name.
pub const COMPONENT_CLIENTS: [(&str, &str); 3] = [
    ("editor_frames", "screenshot"),
    ("osd_frames", "osd"),
    ("lock_frames", "lock"),
];
pub const STARTUP_BINARIES: [&str; 11] = [
    "files",
    "osd",
    "panel",
    "screenshot",
    "stilra-session",
    "stilra-seek",
    "stilra-greeter",
    "wm-portal",
    "stilra-polkit",
    "lock",
    "stilra-notify",
];
const ENERGY_IDLE: [&str; 9] = [
    "files",
    "panel",
    "stilra-notify",
    "lock",
    "osd",
    "screenshot",
    "stilra-greeter",
    "stilra-polkit",
    "wm-portal",
];

/// Companion binaries an area needs next to the compositor.
pub fn companions(area: Option<&str>) -> Vec<&'static str> {
    match area {
        Some("capture") => vec!["wm-portal", "screenshot"],
        Some("churn" | "files") => vec!["files"],
        Some("energy-idle") => ENERGY_IDLE.to_vec(),
        Some("panel") => vec!["panel"],
        Some("idle") => vec![
            "panel",
            "wm-portal",
            "stilra-polkit",
            "stilra-session",
            "osd",
        ],
        Some("startup") => STARTUP_BINARIES.to_vec(),
        _ => Vec::new(),
    }
}

pub fn profile() -> String {
    std::env::var("STILRA_BENCH_PROFILE")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "bench-fast".into())
}

/// Log the elapsed wall time of a benchmark phase to stderr.
pub fn phase<T>(label: &str, body: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let value = body();
    eprintln!("bench {label}: {:.3}s", start.elapsed().as_secs_f64());

    value
}

pub fn target_directory() -> Result<PathBuf> {
    let metadata = cargo::metadata()?;

    metadata
        .get("target_directory")
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| "cargo metadata has no target_directory".into())
}

fn cargo_run(args: &[&str]) -> Result<()> {
    let status = Command::new("cargo")
        .args(["build", "--locked", "--profile", &profile()])
        .args(args)
        .status()
        .map_err(|e| format!("cargo: {e}"))?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("cargo build failed: {status}"))
}

pub fn build_release(input_trace: bool, examples: &[&str]) -> Result<PathBuf> {
    let mut args = vec!["--workspace", "--bins"];

    if input_trace {
        args.extend(["--features", "wm/input-trace"]);
    }

    args.extend(["--example", "flow-client"]);

    if examples.contains(&PORTAL_FRONTEND) {
        args.extend(["--example", "portal-frontend"]);
    }

    cargo_run(&args)?;

    if examples.contains(&WALLPAPER_KERNELS) {
        cargo_run(&[
            "-p",
            "stilra-image",
            "--features",
            "slideshow",
            "--example",
            "wallpaper-kernels",
        ])?;
    }

    if examples.contains(&MPRIS_EVENTS) {
        cargo_run(&["-p", "stilra-mpris", "--example", "mpris-events"])?;
    }

    Ok(target_directory()?.join(profile()))
}

/// The HEAD revision, marked when the tree has uncommitted changes.
pub fn git_revision() -> String {
    if let Some(revision) = std::env::var("WM_BENCH_REVISION")
        .ok()
        .filter(|r| !r.is_empty())
    {
        return revision;
    }

    match git::output(&["rev-parse", "--verify", "--quiet", "HEAD"]) {
        Ok(mut revision) => {
            if git::output(&["status", "--porcelain"]).is_ok_and(|s| !s.is_empty()) {
                revision.push_str(" (uncommitted)");
            }

            revision
        }
        Err(_) => "uncommitted".into(),
    }
}

/// Copies of the bench binaries, immune to rebuilds during the run.
pub struct Snapshot {
    pub directory: PathBuf,
    pub prebuilt: bool,
}

impl Snapshot {
    pub fn wm_bench(&self) -> PathBuf {
        self.directory.join("wm-bench")
    }

    pub fn revision(&self) -> String {
        let revision = git_revision();

        if self.prebuilt {
            format!("{revision} (harness; prebuilt binaries)")
        } else {
            revision
        }
    }

    /// Each measured binary with its SHA-256 digest.
    pub fn binary_hashes(&self) -> Result<Vec<(String, String)>> {
        let mut names: Vec<String> = SNAPSHOT_BINARIES.iter().map(|s| (*s).to_owned()).collect();
        names.push(FLOW_CLIENT.into());
        let every_area = [
            "capture",
            "churn",
            "energy-idle",
            "files",
            "panel",
            "idle",
            "startup",
        ];

        for name in every_area.iter().flat_map(|a| companions(Some(a))) {
            if !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        }

        names.extend([WALLPAPER_KERNELS, MPRIS_EVENTS, PORTAL_FRONTEND].map(String::from));
        names.extend(COMPONENT_CLIENTS.iter().map(|(_, c)| (*c).to_owned()));
        let mut hashes = Vec::new();

        for name in names {
            let path = self.directory.join(&name);

            if path.is_file() && !hashes.iter().any(|(n, _)| *n == name) {
                hashes.push((name, file_sha256(&path)?));
            }
        }

        Ok(hashes)
    }
}

fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Build or reuse a release, then copy its binaries below `out/release`.
pub fn build_snapshot(
    out: &Path,
    input_trace: bool,
    release: Option<&Path>,
    area: Option<&str>,
    only: &[String],
) -> Result<Snapshot> {
    let snapshot = Snapshot {
        directory: out.join("release"),
        prebuilt: release.is_some(),
    };

    let mut examples: Vec<&str> = Vec::new();
    let mut clients: Vec<&str> = Vec::new();
    let wanted = |name: &str| only.is_empty() || only.iter().any(|o| o == name);

    if area == Some("capture") {
        examples.push(PORTAL_FRONTEND);
    }

    if area == Some("components") {
        for (name, binary) in [
            ("wallpaper_kernels", WALLPAPER_KERNELS),
            ("mpris_events", MPRIS_EVENTS),
        ] {
            if wanted(name) {
                examples.push(binary);
            }
        }

        clients.extend(
            COMPONENT_CLIENTS
                .iter()
                .filter(|(n, _)| wanted(n))
                .map(|(_, c)| *c),
        );
    }

    let release = match release {
        Some(dir) => dir.to_owned(),
        None => phase("build", || build_release(input_trace, &examples))?,
    };

    fs::create_dir_all(snapshot.directory.join("examples")).map_err(|e| e.to_string())?;
    let mut binaries: Vec<&str> = SNAPSHOT_BINARIES.to_vec();
    binaries.push(FLOW_CLIENT);
    binaries.extend(companions(area));
    binaries.extend(&examples);
    binaries.extend(&clients);

    for name in binaries {
        let source = release.join(name);

        if !executable(&source) {
            return Err(format!("missing executable: {}", source.display()));
        }

        fs::copy(&source, snapshot.directory.join(name)).map_err(|e| format!("{name}: {e}"))?;
    }

    Ok(snapshot)
}
