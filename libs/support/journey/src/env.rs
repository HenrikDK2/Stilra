//! The private environment of one case process.
//!
//! A case runs in a process of its own (nextest). Before the compositor boots, the
//! process re-executes itself once with an environment built from a short allow list
//! plus private HOME/XDG directories, so nothing from the developer's desktop or
//! another case (WM_*, STILRA_*, WAYLAND_DISPLAY, D-Bus, config) reaches it. App
//! children inherit that environment.

pub(crate) mod clock;
mod data;
mod mesa;

use std::{
    ffi::OsString,
    fs::DirBuilder,
    io,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
};

/// Set in the re-executed process: the case's private root.
pub(crate) const ROOT: &str = "STILRA_JOURNEY_ROOT";
/// Read before the re-exec: `1` gives the case a cold (disabled) Mesa shader cache.
const COLD: &str = "STILRA_JOURNEY_COLD_CACHE";
/// Lavapipe threads per case when the caller sets none (R0: 1-2 on 4 cores).
const LAVAPIPE_THREADS: &str = "2";

/// Variables a case keeps from its parent: tools, libraries, read-only data paths,
/// the test runner's own settings. `XDG_DATA_DIRS` is rebuilt by [`data`].
const KEEP: &[&str] = &[
    "PATH",
    "LD_LIBRARY_PATH",
    "FONTCONFIG_FILE",
    "XDG_CONFIG_DIRS",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    mesa::EGL,
    mesa::GBM,
    "XCURSOR_PATH",
    "TMPDIR",
    "LP_NUM_THREADS",
    "DBUS_TEST_SESSION_CONFIG",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "RUST_BACKTRACE",
    "RUST_LOG",
    "CARGO_TARGET_DIR",
    "USER",
    crate::limits::SCALE,
    "LOGNAME",
];
/// Kept by prefix: cargo and nextest describe the running test through these.
const KEEP_PREFIX: &[&str] = &["CARGO_", "NEXTEST_"];
const DIRS: &[&str] = &["home", "config", "data", "state", "cache", "runtime"];

/// The case's private root, after re-executing into it if this process is not yet.
/// `None` when the case already ran in a process of its own (see [`isolate`]).
pub(crate) fn ensure(name: &str, environment: &[(&str, &str)]) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os(ROOT) {
        return Some(root.into());
    }

    if let Some(test) = shared_process_test() {
        isolate(&test, environment);
        return None;
    }

    let error = reexec(name, environment);
    panic!("journey: enter the case environment: {error}");
}

/// The running test's path when this process may run other tests beside it (plain
/// `cargo test`): a re-exec would carry them all into this case's root and logs.
fn shared_process_test() -> Option<String> {
    if std::env::args().any(|arg| arg == "--exact") {
        return None;
    }
    std::thread::current()
        .name()
        .filter(|name| *name != "main")
        .map(str::to_owned)
}

/// Runs `test` alone in a child process of this binary, which enters its own root, and
/// relays its output to this test's captured output.
fn isolate(test: &str, environment: &[(&str, &str)]) {
    let exe = std::env::current_exe().expect("journey: locate the test binary");
    let output = Command::new(exe)
        .args([
            test,
            "--exact",
            "--include-ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .envs(environment.iter().copied())
        .output()
        .expect("journey: run the case in its own process");
    print!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    assert!(
        output.status.success(),
        "journey: case {test} failed: {}",
        output.status
    );
}

/// Create `root` fresh and private: a stale directory of a reused pid is replaced only when it
/// is a real directory we own; the new one is verified as ours, mode 0700, and not a symlink.
fn create_root(root: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(root) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            verify_private(root, false)?;
            std::fs::remove_dir_all(root)?;
            DirBuilder::new().mode(0o700).create(root)?;
        }
        Err(error) => return Err(error),
    }
    verify_private(root, true)
}

fn verify_private(path: &Path, strict_mode: bool) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    let me = std::fs::metadata("/proc/self")?.uid();
    let bad = if !meta.is_dir() {
        Some("is not a plain directory")
    } else if meta.uid() != me {
        Some("is not owned by the current user")
    } else if strict_mode && meta.mode() & 0o777 != 0o700 {
        Some("is not mode 0700")
    } else {
        None
    };
    match bad {
        Some(why) => Err(io::Error::other(format!(
            "journey root {} {why}",
            path.display()
        ))),
        None => Ok(()),
    }
}

/// The root's directory name. Sockets below it (`run/pipewire-0-manager`) must fit
/// `sun_path` (108 bytes) under a long `TMPDIR` such as CI's nix shell, so the case
/// name is cut short; the pid keeps the name unique.
fn root_name(name: &str, pid: u32) -> String {
    format!("stilra-{name:.24}-{pid}")
}

fn reexec(name: &str, environment: &[(&str, &str)]) -> io::Error {
    let root = std::env::temp_dir().join(root_name(name, std::process::id()));
    if let Err(error) = create_root(&root) {
        return error;
    }

    for dir in DIRS {
        if let Err(error) = DirBuilder::new().mode(0o700).create(root.join(dir)) {
            return error;
        }
    }

    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => return error,
    };

    let mut command = Command::new(&exe);
    command.args(std::env::args_os().skip(1)).env_clear();

    for (key, value) in std::env::vars_os() {
        if keep(&key) {
            command.env(key, value);
        }
    }

    match data::data_dirs(&root) {
        Ok(dirs) => command.env("XDG_DATA_DIRS", dirs),
        Err(error) => return error,
    };

    mesa::configure(
        &mut command,
        Path::new("/etc/stilra/headless-fixtures"),
        Path::new("/nix/store"),
        std::env::var_os("WM_APPS_MESA").as_deref().map(Path::new),
    );

    command.envs(environment.iter().copied());

    let at = |dir: &str| root.join(dir);
    command
        .env(ROOT, &root)
        .env("HOME", at("home"))
        .env("XDG_CONFIG_HOME", at("config"))
        .env("XDG_DATA_HOME", at("data"))
        .env("XDG_STATE_HOME", at("state"))
        .env("XDG_CACHE_HOME", at("cache"))
        .env("XDG_RUNTIME_DIR", at("runtime"))
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}", at("no-bus").display()),
        )
        .env(
            "DBUS_SYSTEM_BUS_ADDRESS",
            format!("unix:path={}", at("no-system-bus").display()),
        )
        .env("LC_ALL", "C.UTF-8")
        .env("TZ", "UTC");

    if std::env::var_os("LP_NUM_THREADS").is_none() {
        command.env("LP_NUM_THREADS", LAVAPIPE_THREADS);
    }

    if let Err(error) = clock::page(&root, &mut command) {
        return error;
    }

    shader_cache(&mut command, &exe);
    font_cache(&root);

    command.exec()
}

fn keep(key: &OsString) -> bool {
    let Some(key) = key.to_str() else {
        return false;
    };

    KEEP.contains(&key) || KEEP_PREFIX.iter().any(|prefix| key.starts_with(prefix))
}

/// Size cap for the shared Mesa shader cache.
const CACHE_MAX_SIZE: &str = "256M";

/// One Mesa shader/pipeline cache shared by every case process and worktree on the
/// host (`$XDG_CACHE_HOME/stilra/mesa/<key>`), keyed by the Mesa store path and CPU
/// model so lavapipe compiles each pipeline once per machine, not once per worktree.
fn shader_cache(command: &mut Command, exe: &Path) {
    if std::env::var_os(COLD).is_some_and(|cold| cold == "1") {
        command.env("MESA_SHADER_CACHE_DISABLE", "true");
        return;
    }

    let cache = match shared_cache_root() {
        Some(root) => root.join("stilra/mesa").join(cache_key()),
        None => crate::shot::target_dir(exe).join("journey-cache/mesa"),
    };
    command
        .env("MESA_SHADER_CACHE_DIR", cache)
        .env("MESA_SHADER_CACHE_MAX_SIZE", CACHE_MAX_SIZE);
}

/// Fontconfig scans the font directories into `$XDG_CACHE_HOME/fontconfig`; link that
/// private directory to a shared one keyed by the fonts configuration (its store path)
/// so no case rescans the fonts. Best effort: a failure leaves the cache private.
fn font_cache(root: &Path) {
    let (Some(shared), Some(fonts)) = (shared_cache_root(), std::env::var("FONTCONFIG_FILE").ok())
    else {
        return;
    };

    let shared = shared
        .join("stilra/fontconfig")
        .join(fnv(&[fonts.as_bytes()]));

    if DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&shared)
        .is_ok()
    {
        let _ = std::os::unix::fs::symlink(shared, root.join("cache/fontconfig"));
    }
}

fn shared_cache_root() -> Option<PathBuf> {
    let absolute = |path: OsString| Some(PathBuf::from(path)).filter(|path| path.is_absolute());

    std::env::var_os("XDG_CACHE_HOME")
        .and_then(absolute)
        .or_else(|| {
            std::env::var_os("HOME")
                .and_then(absolute)
                .map(|home| home.join(".cache"))
        })
}

/// FNV-1a over the Mesa/lavapipe location and the CPU model.
fn cache_key() -> String {
    let mesa = ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "WM_APPS_MESA"]
        .iter()
        .find_map(|key| std::env::var(key).ok())
        .unwrap_or_default();
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|info| {
            info.lines()
                .find(|line| line.starts_with("model name"))
                .map(str::to_owned)
        })
        .unwrap_or_default();

    fnv(&[mesa.as_bytes(), cpu.as_bytes()])
}

fn fnv(parts: &[&[u8]]) -> String {
    let hash = parts
        .iter()
        .flat_map(|part| part.iter().copied().chain([0]))
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_is_private_and_symlinks_are_refused() {
        let base = std::env::temp_dir().join(format!("stilra-envtest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir(&base).unwrap();
        let root = base.join("root");
        create_root(&root).unwrap();
        assert_eq!(std::fs::metadata(&root).unwrap().mode() & 0o777, 0o700);
        create_root(&root).unwrap(); // stale directory of our own is replaced
        let link = base.join("link");
        std::os::unix::fs::symlink(&base, &link).unwrap();
        assert!(create_root(&link).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn pipewire_sockets_fit_under_the_ci_tmpdir() {
        let tmp = Path::new("/home/runner/work/_temp/nix-shell.XXXXXX");
        let socket = tmp
            .join(root_name("portal_cast_stream_pipewire", 4_194_304))
            .join("run/pipewire-0-manager");

        // `sun_path` holds 108 bytes including the terminating null.
        assert!(socket.as_os_str().len() < 108, "{}", socket.display());
    }
}
