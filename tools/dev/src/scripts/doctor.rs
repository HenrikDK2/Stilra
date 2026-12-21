//! `doctor [docs|journey|nix]`: offline readiness check. May also run before Just is installed.

use super::cloud_env::{self, Setting};
use super::env_util::{find_in, var};
use crate::common::repo;
use std::path::{Path, PathBuf};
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

fn journey_checks(doctor: &mut Doctor) {
    let dir = |name: &str| var(name).is_some_and(|path| Path::new(&path).is_dir());
    let fonts = dir("JOURNEY_FONTS");
    doctor.report("Journey fonts", fonts);
    doctor.report("Sandbox store", Path::new("/nix/store").is_dir());
    let mesa = var("WM_APPS_MESA").map(|m| PathBuf::from(m).join("share/vulkan/icd.d"));
    let found = mesa.is_some_and(|icd| exists_matching(&icd, "lvp_icd", ".json"));
    doctor.report("Mesa Lavapipe manifest (WM_APPS_MESA)", found);
    // Match the launcher's namespaces without exposing the checkout or a writable home.
    let probe = find_in(&doctor.path(), "true").and_then(|p| resolve_dir(&p));
    let probe = probe.map(|p| p.display().to_string()).unwrap_or_default();
    let mounts: Vec<&str> = if probe.starts_with("/nix/store/") {
        vec!["--ro-bind", "/nix/store", "/nix/store"]
    } else {
        vec![
            "--ro-bind",
            "/usr",
            "/usr",
            "--ro-bind-try",
            "/lib",
            "/lib",
            "--ro-bind-try",
            "/lib64",
            "/lib64",
        ]
    };
    let mut args = vec![
        "--unshare-all",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--clearenv",
    ];
    args.extend(mounts);
    args.extend(["--", probe.as_str()]);
    let ok = doctor
        .command("bwrap", &args)
        .status()
        .is_ok_and(|status| status.success());
    doctor.report("Bubblewrap namespace launch", ok);
}

/// `program` with only its directory's links resolved. Nix links `true` to one `coreutils` binary
/// that picks its command by the name it was started with, so the file name must survive.
fn resolve_dir(program: &Path) -> Option<PathBuf> {
    let dir = std::fs::canonicalize(program.parent()?).ok()?;

    Some(dir.join(program.file_name()?))
}

fn gate_dependencies(doctor: &mut Doctor, native: &str) {
    let path = doctor.path();

    for tool in ["glslangValidator", "spirv-val", "cargo-nextest", "bwrap"] {
        if find_in(&path, tool).is_none() {
            println!("Gate dependency missing  {tool}");
        }
    }

    if !var("JOURNEY_FONTS").is_some_and(|path| Path::new(&path).is_dir()) {
        println!("Gate dependency missing  JOURNEY_FONTS");
    }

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

fn main_checks(doctor: &mut Doctor, task: &str, cloud: &[Setting]) {
    let root = repo::root();
    let pin = cloud_env::toolchain(root).unwrap_or_default();
    let version = doctor.output("rustc", &["--version"]);
    // A nightly pin `nightly-YYYY-MM-DD` prints `-nightly (HASH YYYY-MM-DD)` of the day before.
    let pinned = match pin.strip_prefix("nightly-") {
        Some(_) => version.contains("-nightly ("),
        None => version.contains(&format!("rustc {pin} ")),
    };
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
        journey_checks(doctor);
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
mod tests {
    use super::*;
    use crate::common::testing::TempDir;
    use std::os::unix::fs::symlink;

    #[test]
    fn resolving_a_program_keeps_its_name() {
        let dir = TempDir::new("doctor-probe");
        dir.write("store/coreutils", "");
        symlink("coreutils", dir.join("store/true")).unwrap();
        symlink("store", dir.join("profile")).unwrap();
        let store = std::fs::canonicalize(dir.join("store")).unwrap();

        assert_eq!(
            resolve_dir(&dir.join("profile/true")),
            Some(store.join("true"))
        );
    }
}
