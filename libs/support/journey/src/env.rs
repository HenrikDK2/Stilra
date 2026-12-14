//! The private environment of one case process.
//!
//! A case runs in a process of its own (nextest). Before the compositor boots, the
//! process re-executes itself once with an environment built from a short allow list
//! plus private HOME/XDG directories, so nothing from the developer's desktop or
//! another case (WM_*, STILRA_*, WAYLAND_DISPLAY, D-Bus, config) reaches it. App
//! children inherit that environment.

use std::{
    ffi::OsString,
    fs::DirBuilder,
    io,
    os::unix::{fs::DirBuilderExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};

/// Set in the re-executed process: the case's private root.
const ROOT: &str = "STILRA_JOURNEY_ROOT";
/// Read before the re-exec: `1` gives the case a cold (disabled) Mesa shader cache.
const COLD: &str = "STILRA_JOURNEY_COLD_CACHE";
/// Lavapipe threads per case when the caller sets none (R0: 1-2 on 4 cores).
const LAVAPIPE_THREADS: &str = "2";

/// Variables a case keeps from its parent: tools, libraries, read-only data paths,
/// the test runner's own settings.
const KEEP: &[&str] = &[
    "PATH",
    "LD_LIBRARY_PATH",
    "FONTCONFIG_FILE",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_DIRS",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "XCURSOR_PATH",
    "TMPDIR",
    "LP_NUM_THREADS",
    "DBUS_TEST_SESSION_CONFIG",
    "RUST_BACKTRACE",
    "RUST_LOG",
    "CARGO_TARGET_DIR",
    "USER",
    "LOGNAME",
];
/// Kept by prefix: cargo and nextest describe the running test through these.
const KEEP_PREFIX: &[&str] = &["CARGO_", "NEXTEST_"];
const DIRS: &[&str] = &["home", "config", "data", "state", "cache", "runtime"];

/// The case's private root, after re-executing into it if this process is not yet.
pub(crate) fn ensure(name: &str, environment: &[(&str, &str)]) -> PathBuf {
    if let Some(root) = std::env::var_os(ROOT) {
        return root.into();
    }

    let error = reexec(name, environment);
    panic!("journey: enter the case environment: {error}");
}

fn reexec(name: &str, environment: &[(&str, &str)]) -> io::Error {
    let root = std::env::temp_dir().join(format!("stilra-journey-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);

    for dir in DIRS {
        if let Err(error) = DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root.join(dir))
        {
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

    shader_cache(&mut command, &exe);

    command.exec()
}

fn keep(key: &OsString) -> bool {
    let Some(key) = key.to_str() else {
        return false;
    };

    KEEP.contains(&key) || KEEP_PREFIX.iter().any(|prefix| key.starts_with(prefix))
}

/// One Mesa shader/pipeline cache shared by every case process of the build, so
/// lavapipe compiles each pipeline once per build tree instead of once per case.
fn shader_cache(command: &mut Command, exe: &Path) {
    if std::env::var_os(COLD).is_some_and(|cold| cold == "1") {
        command.env("MESA_SHADER_CACHE_DISABLE", "true");
        return;
    }

    let cache = crate::shot::target_dir(exe).join("journey-cache/mesa");
    command.env("MESA_SHADER_CACHE_DIR", cache);
}
