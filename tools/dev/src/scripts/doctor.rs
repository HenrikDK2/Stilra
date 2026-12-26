//! `doctor [docs|journey|nix]`: offline readiness check. May also run before Just is installed.

mod journey;

use super::cloud_env::{self, Setting};
use super::env_util::{find_in, var};
use crate::common::repo;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

struct Doctor {
    env: Vec<(String, String)>,
    failed: bool,
}

impl Doctor {
    fn command(&self, program: &str, args: &[&str]) -> Command {
        let mut command = Command::new(program);
        command
            .args(args)
            .env("RUSTUP_AUTO_INSTALL", "0")
            .envs(self.env.iter().cloned());
        command
    }

    fn passes(&self, program: &str, args: &[&str]) -> bool {
        let mut command = self.command(program, args);

        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn report(&mut self, name: &str, ok: bool) {
        println!("{} {name}", if ok { "ok   " } else { "FAIL " });
        self.failed |= !ok;
    }

    fn check(&mut self, name: &str, program: &str, args: &[&str]) {
        let ok = self.passes(program, args);
        self.report(name, ok);
    }

    fn path(&self) -> String {
        let env = self
            .env
            .iter()
            .find(|(name, _)| name == "PATH")
            .map(|(_, v)| v.clone());
        env.or_else(|| std::env::var("PATH").ok())
            .unwrap_or_default()
    }

    fn output(&self, program: &str, args: &[&str]) -> String {
        let output = self.command(program, args).stderr(Stdio::null()).output();
        output
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    }
}

fn exists_matching(directory: &Path, prefix: &str, suffix: &str) -> bool {
    std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(prefix) && name.ends_with(suffix)
        })
}

/// Whether the dynamic loader can plausibly find `library`.
fn library_found(library: &str) -> bool {
    let mut dirs: Vec<String> = var("LD_LIBRARY_PATH")
        .unwrap_or_default()
        .split(':')
        .map(String::from)
        .collect();
    dirs.extend(
        [
            "/usr/lib/x86_64-linux-gnu",
            "/usr/lib",
            "/lib/x86_64-linux-gnu",
            "/lib",
            "/usr/lib64",
            "/lib64",
            "/usr/local/lib",
        ]
        .map(String::from),
    );
    dirs.iter().any(|dir| Path::new(dir).join(library).exists())
}

fn nix_checks(doctor: &mut Doctor) {
    let flakes = "nix-command flakes";
    doctor.check(
        "Nix with flakes enabled",
        "nix",
        &[
            "--offline",
            "--extra-experimental-features",
            flakes,
            "eval",
            "--expr",
            "1",
        ],
    );
    doctor.check(
        "Nix store",
        "nix",
        &[
            "--offline",
            "--extra-experimental-features",
            "nix-command",
            "store",
            "ping",
        ],
    );
    let kvm = |write| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(write)
            .open("/dev/kvm")
            .is_ok()
    };

    if !kvm(false) || !kvm(true) {
        println!("Optional KVM unavailable for accelerated VM tests");
    }
}

fn gate_dependencies(doctor: &mut Doctor, native: &str) {
    let path = doctor.path();

    for tool in ["glslangValidator", "spirv-val", "cargo-nextest", "bwrap"] {
        doctor.report(
            &format!("Gate dependency {tool}"),
            find_in(&path, tool).is_some(),
        );
    }

    doctor.report(
        "JOURNEY_FONTS",
        var("JOURNEY_FONTS").is_some_and(|path| Path::new(&path).is_dir()),
    );

    doctor.report("Lavapipe library", library_found("libvulkan_lvp.so"));
    let manifest = Path::new(native).join("usr/share/vulkan/icd.d/lvp_icd.json");
    doctor.report("Lavapipe manifest", std::fs::File::open(manifest).is_ok());
    let exe = std::env::current_exe().unwrap_or_default();
    let exe = exe.to_str().unwrap_or_default();

    if doctor.passes(exe, &["cloud-packages", "guest", "--check"]) {
        println!("Guest packages cached");
    } else {
        println!("Guest packages cold (agent-guest downloads on demand)");
    }
}

fn compiler_matches(
    pin: &str,
    version: &str,
    executable: Option<&Path>,
    rustup_version: impl FnOnce() -> String,
) -> bool {
    if pin.is_empty() || version.trim().is_empty() {
        return false;
    }

    if pin.starts_with("nightly-") {
        if !version.contains("-nightly (") {
            return false;
        }

        let matches_store = executable.is_some_and(|path| {
            path.starts_with("/nix/store")
                && path
                    .ancestors()
                    .nth(2)
                    .and_then(Path::file_name)
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(pin))
        });
        matches_store || rustup_version().trim() == version.trim()
    } else {
        version.starts_with(&format!("rustc {pin} "))
    }
}

fn main_checks(doctor: &mut Doctor, task: &str, cloud: &[Setting]) {
    let root = repo::root();
    let pin = cloud_env::toolchain(root).unwrap_or_default();
    let version = doctor.output("rustc", &["--version"]);
    let executable = find_in(&doctor.path(), "rustc").and_then(|path| path.canonicalize().ok());
    let rustup = || doctor.output("rustup", &["run", &pin, "rustc", "--version"]);
    let pinned = compiler_matches(&pin, &version, executable.as_deref(), rustup);
    doctor.report(&format!("rustc {pin}"), pinned);
    doctor.check("Just recipes", "just", &["--list"]);

    if task == "docs" {
        doctor.check(
            "Locked workspace metadata",
            "cargo",
            &[
                "metadata",
                "--format-version",
                "1",
                "--no-deps",
                "--locked",
                "--offline",
            ],
        );
        let merge = doctor.passes("git", &["merge-base", "refs/heads/main", "HEAD"])
            || doctor.passes("git", &["merge-base", "refs/remotes/origin/main", "HEAD"]);
        doctor.report("Local or remote main merge base", merge);
        return;
    }

    doctor.check(
        "Cargo dependencies (locked, offline)",
        "cargo",
        &["fetch", "--locked", "--offline"],
    );

    if task == "all" {
        doctor.check("Clippy", "cargo", &["clippy", "--version"]);
    }

    doctor.check("Mold", "mold", &["--version"]);

    if task == "journey" {
        journey::checks(doctor);
    }

    let native = cloud
        .iter()
        .find(|s| s.name == "native")
        .map(|s| s.value.clone());

    if task == "all" && cloud.iter().any(|s| s.name == "just_root") {
        gate_dependencies(doctor, native.as_deref().unwrap_or_default());
    }
}

fn run_task(task: &str) -> bool {
    let nix_missing = find_in(&std::env::var("PATH").unwrap_or_default(), "nix").is_none();
    let mut cloud = Vec::new();

    if task != "nix" && nix_missing && Path::new(&cloud_env::tools_dir()).is_dir() {
        match cloud_env::settings() {
            Ok(settings) => cloud = settings,
            Err(message) => {
                eprintln!("{message}");
                return false;
            }
        }

        println!("Native cloud build (Nix gates unavailable)");
    }

    let env = cloud
        .iter()
        .filter(|s| s.exported)
        .map(|s| (s.name.to_string(), s.value.clone()))
        .collect();
    let mut doctor = Doctor { env, failed: false };

    if task == "nix" {
        nix_checks(&mut doctor);
        return !doctor.failed;
    }

    main_checks(&mut doctor, task, &cloud);

    if task != "docs" {
        if task == "journey" && doctor.failed {
            println!("Use a namespace-capable Nix development host or the journey CI job.");
        }

        let built = cloud
            .iter()
            .find(|s| s.name == "CARGO_BUILD_BUILD_DIR")
            .map(|s| s.value.clone());
        let base = built
            .or_else(|| var("CARGO_BUILD_BUILD_DIR"))
            .or_else(|| var("CARGO_TARGET_DIR"));
        let base = base.unwrap_or_else(|| ".target".into());

        for profile in ["debug", "bench-fast", "release"] {
            let dir = format!("{base}/{profile}");
            let warm =
                Path::new(&dir).join("deps").is_dir() || Path::new(&dir).join("build").is_dir();
            println!(
                "{}  {dir}",
                if warm {
                    "Cache present"
                } else {
                    "Cache cold   "
                }
            );
        }
    }

    !doctor.failed
}

pub fn run(args: &[String]) -> ExitCode {
    let task = args.first().map_or("all", String::as_str);

    if args.len() > 1 || !["all", "docs", "journey", "nix"].contains(&task) {
        eprintln!("usage: tools/scripts/dev/doctor [docs|journey|nix]");
        return ExitCode::from(2);
    }

    if run_task(task) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod toolchain_tests {
    use super::*;

    #[test]
    fn unrelated_nightly_does_not_satisfy_the_pinned_toolchain() {
        let version = "rustc 1.102.0-nightly (fixture 2026-12-03)";
        let pin = "nightly-2026-12-04";
        let compiler =
            Path::new("/nix/store/hash-rust-minimal-1.102.0-nightly-2026-12-04/bin/rustc");
        let wrong = Path::new("/nix/store/hash-rust-minimal-1.102.0-nightly-2026-12-05/bin/rustc");
        assert!(compiler_matches(pin, version, Some(compiler), String::new));
        assert!(!compiler_matches(pin, version, Some(wrong), String::new));
        assert!(compiler_matches(pin, version, None, || version.to_owned()));
        assert!(!compiler_matches(pin, version, None, || version.replace("fixture", "another")));
    }
}
