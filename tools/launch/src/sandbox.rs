//! `stilra-launch sandbox`: run a desktop test in an empty mount, process, network and IPC
//! namespace (bubblewrap). Port of the former `tools/scripts/dev/sandbox` Python.

use crate::common::process::which;
use crate::common::{Result, repo, slot};
use crate::host;
use crate::sandbox_env::{
    Args, cargo_registry, environment, gpu, group_file, make_profile_dir, mount_checkout,
    nix_binary, shell_bind,
};

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Environment variables passed through unchanged.
const PASS: &[&str] = &[
    "LD_LIBRARY_PATH",
    "PKG_CONFIG_PATH",
    "FONTCONFIG_FILE",
    "WM_APPS_MESA",
    "WM_BENCH_REVISION",
    "WM_BENCH_RENDERER",
    "WM_BENCH_FOCUS_REDRAW",
    "WM_BENCH_TIMEOUT",
    "WM_VK_RENDER_NODE",
    "WM_BENCH_SLOT_ACTIVE",
    "WM_MULTIMONITOR_MIXED",
    "WM_TEST_KMS_DRAG_STALL_MS",
    "XDG_DESKTOP_PORTAL_LIBEXEC",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "RUST_TEST_THREADS",
    "DBUS_TEST_SESSION_CONFIG",
    "STILRA_ROBUSTNESS_ITERATIONS",
    "STILRA_BENCH_PROFILE",
    "STILRA_PROFILE_SAMPLER",
    "STILRA_SHM_COPY_THREAD",
    "STILRA_BENCH_SHM_PREAD",
    "STILRA_STRESS_DISK_ATLAS",
    "LANG",
    "JOURNEY_COMPOSITOR",
    "JOURNEY_FILES_RUNTIME",
    "JOURNEY_LOOK",
    "JOURNEY_RENDERERS",
    "JOURNEY_TIMEOUT_SCALE",
    "JOURNEY_WORKERS",
    "JOURNEY_PICKER_FRAMES",
    "WM_TEST_TIME_SCALE",
    "XCURSOR_PATH",
    // Read at compile time: without it the sandbox rebuilds the crates the host built with it.
    "STILRA_OPENVPN_AUTH_DIALOG",
    "STILRA_ZIP_BSDTAR",
];

const SETUP: &str = r#"while [ "$1" != -- ]; do
  if [ -e "$1" ] || [ -L "$1" ]; then echo "sandbox exposed $1" >&2; exit 1; fi
  shift
done
shift
for card in /dev/dri/card*; do
  if [ -e "$card" ] || [ -L "$card" ]; then echo "sandbox exposed $card" >&2; exit 1; fi
done
mkdir -p "$HOME/Pictures/Screenshots" "$XDG_DATA_HOME/Trash" "$XDG_CONFIG_HOME" \
  "$XDG_STATE_HOME" "$XDG_CACHE_HOME" "$CARGO_HOME" || exit 1
exec "$@""#;

pub fn run(args: &[String]) -> ExitCode {
    match launch(args) {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// What the command line asks for.
struct Request<'a> {
    bench: bool,
    /// Resolved path of the runtime that AppImages of the tests use.
    appimage: Option<PathBuf>,
    command: &'a [String],
}

impl<'a> Request<'a> {
    fn parse(words: &'a [String]) -> Result<Self> {
        let mut command = words;
        let bench = command.first().is_some_and(|a| a == "--bench");

        if bench {
            command = &command[1..];
        }

        let mut appimage = None;
        if command.first().is_some_and(|a| a == "--appimage-runtime") {
            let path = command
                .get(1)
                .filter(|path| !path.is_empty() && *path != "--")
                .ok_or("sandbox: --appimage-runtime requires a path")?;
            appimage = Some(host::resolve(Path::new(path))?);
            command = &command[2..];
        }
        if command.first().is_some_and(|arg| arg == "--") {
            command = &command[1..];
        }

        if command.is_empty() {
            return Err(
                "usage: sandbox [--bench] [--appimage-runtime PATH] COMMAND [ARG ...]".into(),
            );
        }

        Ok(Self {
            bench,
            appimage,
            command,
        })
    }
}

/// The build output, the one writable part of the checkout. It must be the worktree's own.
fn build_output(repo: &Path, appimage: Option<&Path>) -> Result<PathBuf> {
    let target_env =
        std::env::var_os("CARGO_TARGET_DIR").map_or(repo.join(".target"), PathBuf::from);
    let target = host::resolve(&target_env)?;

    if target != repo.join(".target") {
        return Err("sandbox requires build output in the worktree .target".into());
    }

    if appimage.is_some_and(|runtime| !runtime.starts_with(&target)) {
        return Err("sandbox AppImage runtime must be in the worktree .target".into());
    }

    Ok(target)
}

fn refuse_host_state(home: &Path, target: &Path) -> Result<()> {
    for path in host::host_state_paths(home)? {
        if path.starts_with(target) || target.starts_with(&path) {
            return Err(format!(
                "sandbox build output overlaps host state: {}",
                path.display()
            ));
        }
    }

    Ok(())
}

/// Files of the system that programs look up by their fixed path.
fn system_files(args: &mut Args, target: &Path) -> Result<()> {
    for path in ["/etc/passwd", "/etc/os-release"] {
        args.same("--ro-bind", path);
    }

    args.bind("--ro-bind", group_file(target)?, "/etc/group");

    for (path, name) in [
        ("/bin/sh", "bash"),
        ("/bin/bash", "bash"),
        ("/usr/bin/env", "env"),
    ] {
        args.bind("--ro-bind", nix_binary(path, name)?, path);
    }

    let fonts = std::env::var_os("JOURNEY_FONTS").ok_or("JOURNEY_FONTS is not set")?;
    args.bind("--ro-bind", fonts, "/usr/share/fonts");

    Ok(())
}

/// The variables of this process that the sandboxed command gets too.
fn pass_environment(clean: &mut Vec<(String, String)>) {
    for key in PASS {
        if let Ok(value) = std::env::var(key) {
            clean.push(((*key).into(), value));
        }
    }

    if let Some(index) = slot::ACTIVE_SLOT.get() {
        clean.retain(|(key, _)| key != "WM_BENCH_SLOT_ACTIVE");
        clean.push(("WM_BENCH_SLOT_ACTIVE".into(), index.to_string()));
    }

    let xdg = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    clean.push(("XDG_DATA_DIRS".into(), format!("/usr/share:{xdg}")));
}

fn launch(words: &[String]) -> Result<u8> {
    let request = Request::parse(words)?;
    let bwrap = which("bwrap").ok_or("sandbox unavailable: bubblewrap required")?;
    let repo = repo::root().to_path_buf();
    let appimage = request.appimage.as_deref();
    let target = build_output(&repo, appimage)?;

    if request.bench {
        slot::claim()?;
    }

    let user = host::user();
    let home = user.home.clone();
    refuse_host_state(&home, &target)?;
    fs::create_dir_all(&target).map_err(|error| format!("{}: {error}", target.display()))?;
    let runtime = format!("/run/user/{}", user.uid);
    let mut args = base_args(bwrap, &repo, &target, &runtime, appimage);
    system_files(&mut args, &target)?;
    let shell = shell_bind(&mut args, &user)?;
    let (cargo_in_box, mut mounts) = cargo_registry(&mut args, &home, &repo)?;
    let mut clean = environment(&user, &runtime, &shell, &cargo_in_box, &target);
    mount_checkout(&mut args, &repo, &target);
    mounts.push(repo.clone());
    make_profile_dir(&mut args, &mut clean)?;
    pass_environment(&mut clean);

    for (key, value) in &clean {
        args.setenv(key, value);
    }

    args.0
        .extend(["--", "/bin/sh", "-ec", SETUP, "sandbox"].map(OsString::from));
    args.0.extend(host::host_paths(&home, &runtime, &mounts));
    args.0.push("--".into());
    args.0.extend(request.command.iter().map(OsString::from));
    let status = Command::new(&args.0[0]).args(&args.0[1..]).status();
    let status = status.map_err(|e| format!("bwrap: {e}"))?;

    Ok(exit_byte(&status))
}

fn exit_byte(status: &std::process::ExitStatus) -> u8 {
    use std::os::unix::process::ExitStatusExt;

    status.code().map_or_else(
        || 128 + status.signal().unwrap_or(0) as u8,
        |code| code as u8,
    )
}

/// Namespaces, mounts and tmpfs layout shared by every sandbox run.
fn base_args(
    bwrap: PathBuf,
    repo: &Path,
    target: &Path,
    runtime: &str,
    appimage: Option<&Path>,
) -> Args {
    let mut args = Args::default();
    args.0.push(bwrap.into());
    args.add(&[
        "--unshare-all",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--clearenv",
    ]);
    args.same("--ro-bind", "/nix/store");
    args.bind("--ro-bind", repo, "/workspace");
    args.bind("--bind", target, "/workspace/.target");
    args.add(&["--proc", "/proc"]);
    args.bind(
        "--ro-bind",
        repo.join("tools/scripts/dev/sandbox"),
        "/etc/stilra/headless-fixtures",
    );
    // Journey frame dumps (6 MB per frame) outgrow the default half-of-RAM tmpfs.
    args.add(&[
        "--size",
        &(12u64 << 30).to_string(),
        // As on a host: a 0755 /tmp owned by root would pass for a trusted directory.
        "--perms",
        "1777",
        "--tmpfs",
        "/tmp",
        "--tmpfs",
        "/home",
    ]);
    args.add(&[
        "--dir",
        "/home/journey",
        "--tmpfs",
        runtime,
        "--chmod",
        "0700",
        runtime,
    ]);
    args.add(&["--dev", "/dev", "--tmpfs", "/dev/shm"]);

    if let Some(runtime_file) = &appimage {
        // Use the gated fixture instead of NixOS's host binfmt interpreter.
        args.bind("--ro-bind", runtime_file, "/run/binfmt/appimage_type_2");
    }

    args.bind("--dev-bind-try", "/dev/udmabuf", "/dev/udmabuf");
    args.bind(
        "--ro-bind-try",
        "/sys/devices/virtual/powercap",
        "/sys/devices/virtual/powercap",
    );
    gpu(&mut args);
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appimage_runtime_option_requires_a_path() {
        for words in [
            &["--appimage-runtime"][..],
            &["--bench", "--appimage-runtime"],
        ] {
            assert!(
                Request::parse(
                    &words
                        .iter()
                        .map(|word| (*word).to_string())
                        .collect::<Vec<_>>()
                )
                .is_err()
            );
        }
    }

    #[test]
    fn sandbox_build_path_can_be_missing_and_relative() {
        let path = Path::new("not-yet-created/subdir");
        let absolute = host::resolve(path).unwrap();
        assert!(absolute.is_absolute());
        assert!(absolute.ends_with(path));
    }
}
