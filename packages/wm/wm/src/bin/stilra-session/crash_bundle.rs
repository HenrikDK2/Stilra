//! Detached crash-bundle collection after an abnormal compositor exit.
use std::{
    ffi::{OsStr, OsString},
    os::unix::{process::CommandExt, process::ExitStatusExt},
    path::Path,
    process::{Command, ExitStatus, Stdio},
};

/// Whether the compositor ended abnormally without anyone asking it to stop.
pub fn is_crash(status: ExitStatus, stop_requested: bool, is_stop_signal: fn(i32) -> bool) -> bool {
    !stop_requested && !status.success() && !status.signal().is_some_and(is_stop_signal)
}

/// `stilra-crash-report --auto`, as a transient user unit when `unit` is given (it then
/// outlives the session scope), else as a plain child in its own process group.
fn command(program: &OsStr, unit: Option<&str>) -> Command {
    let mut command = match unit {
        Some(unit) => {
            let mut command = Command::new("systemd-run");
            command
                .args(["--user", "--collect", "--quiet"])
                .arg(format!("--unit=stilra-crash-report-{unit}"))
                .args(["-p", "Nice=19", "-p", "IOSchedulingClass=idle"]);
            for name in ["PATH", "STILRA_LOG_DIR"] {
                if let Some(value) = std::env::var_os(name) {
                    let mut setting = OsString::from(format!("--setenv={name}="));
                    setting.push(value);
                    command.arg(setting);
                }
            }

            command.arg(program);
            command
        }
        None => Command::new(program),
    };

    command
        .arg("--auto")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);

    command
}

/// Whether a systemd user manager is reachable (its private socket exists).
fn user_manager(runtime_dir: Option<OsString>) -> bool {
    runtime_dir.is_some_and(|dir| Path::new(&dir).join("systemd/private").exists())
}

/// Start the report outside the session, never waiting for it. The script debounces
/// bursts, runs at the lowest priority and refuses to run as root.
pub fn spawn() {
    let program =
        std::env::var_os("STILRA_CRASH_REPORT").unwrap_or_else(|| "stilra-crash-report".into());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
        .to_string();
    let unit = user_manager(std::env::var_os("XDG_RUNTIME_DIR")).then_some(stamp);
    let result = command(&program, unit.as_deref())
        .spawn()
        .or_else(|_| command(&program, None).spawn());

    match result {
        Ok(_child) => stilra_log::event!(
            stilra_log::Level::Info,
            "crash",
            "crash bundle collection started"
        ),
        Err(error) => stilra_log::event!(
            stilra_log::Level::Warn,
            "crash",
            "crash bundle not started: {error}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(raw: i32) -> ExitStatus {
        ExitStatus::from_raw(raw)
    }

    /// A burst of three crashes yields exactly one zip holding the wm crash log.
    #[test]
    fn burst_of_crashes_makes_one_zip_with_the_wm_crash_log() {
        use std::{fs, os::unix::fs::PermissionsExt, path::Path};

        // /tmp, not TMPDIR: a dev shell's TMPDIR is private to root, and as root the
        // script runs as an unprivileged user that must reach this directory.
        let root = Path::new("/tmp").join(format!("stilra-crash-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let logs = root.join("logs");
        fs::create_dir_all(&logs).unwrap();
        fs::write(logs.join("crash-wm-1-2.log"), "panicked at profile.rs\n").unwrap();
        fs::write(logs.join("stilra-session.log"), "").unwrap();
        let script = root.join("stilra-crash-report");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts/dev/stilra-crash-report"),
            &script,
        )
        .unwrap();

        for path in [&root, &logs, &script] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o777)).unwrap();
        }

        fs::set_permissions(
            logs.join("stilra-session.log"),
            fs::Permissions::from_mode(0o666),
        )
        .unwrap();
        fs::set_permissions(
            logs.join("crash-wm-1-2.log"),
            fs::Permissions::from_mode(0o666),
        )
        .unwrap();

        let root_user = Command::new("id").arg("-u").output().unwrap().stdout == b"0\n";
        let can_drop = root_user
            && Command::new("setpriv")
                .args(["--reuid=65534", "--regid=65534", "--clear-groups", "true"])
                .status()
                .is_ok_and(|status| status.success());
        let zip_count = |dir: &Path| {
            fs::read_dir(dir)
                .unwrap()
                .filter(|entry| {
                    entry
                        .as_ref()
                        .unwrap()
                        .path()
                        .extension()
                        .is_some_and(|ext| ext == "zip")
                })
                .count()
        };

        if root_user && !can_drop {
            // Sandboxed root with no unprivileged user: the script must refuse to run.
            let status = Command::new(&script)
                .arg("--auto")
                .env("HOME", &root)
                // The dev shell's TMPDIR may not be writable by the dropped user.
                .env("TMPDIR", &root)
                .env("STILRA_LOG_DIR", &logs)
                .env("STILRA_CRASH_SETTLE", "0")
                .status()
                .unwrap();
            assert!(status.success());
            assert_eq!(zip_count(&root), 0);
            let _ = fs::remove_dir_all(&root);
            return;
        }

        for _ in 0..3 {
            let mut command = if root_user {
                // The script refuses to run as root.
                let mut command = Command::new("setpriv");
                command.args(["--reuid=65534", "--regid=65534", "--clear-groups"]);
                command.arg(&script);
                command
            } else {
                Command::new(&script)
            };
            let status = command
                .arg("--auto")
                .env("HOME", &root)
                // The dev shell's TMPDIR may not be writable by the dropped user.
                .env("TMPDIR", &root)
                .env("STILRA_LOG_DIR", &logs)
                .env("STILRA_CRASH_SETTLE", "0")
                .env("STILRA_CRASH_DEBOUNCE", "60")
                .status()
                .unwrap();
            assert!(status.success());
        }

        let zips: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .filter_map(|entry| entry.ok()?.path().into())
            .filter(|path: &std::path::PathBuf| path.extension().is_some_and(|ext| ext == "zip"))
            .collect();
        assert_eq!(zips.len(), 1, "{zips:?}");
        // Entry names are stored uncompressed in the zip directory.
        let bytes = fs::read(&zips[0]).unwrap();
        let name = b"logs/crash-wm-1-2.log";
        assert!(bytes.windows(name.len()).any(|window| window == name));
        let log = fs::read_to_string(logs.join("stilra-session.log")).unwrap();
        assert!(log.contains("crash bundle saved:"), "{log}");
        let _ = fs::remove_dir_all(&root);
    }

    fn argv(command: &Command) -> Vec<String> {
        std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|part| part.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn systemd_run_path_escapes_the_session_scope() {
        let argv = argv(&command(OsStr::new("/bin/report"), Some("42")));
        assert_eq!(argv[0], "systemd-run");

        for expected in [
            "--user",
            "--collect",
            "--quiet",
            "--unit=stilra-crash-report-42",
            "Nice=19",
            "IOSchedulingClass=idle",
        ] {
            assert!(
                argv.iter().any(|arg| arg == expected),
                "{expected} in {argv:?}"
            );
        }
        assert_eq!(&argv[argv.len() - 2..], ["/bin/report", "--auto"]);
    }

    #[test]
    fn fallback_runs_the_script_directly() {
        assert_eq!(
            argv(&command(OsStr::new("/bin/report"), None)),
            ["/bin/report", "--auto"]
        );
    }

    #[test]
    fn user_manager_needs_its_private_socket() {
        let dir = std::env::temp_dir().join(format!("stilra-um-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("systemd")).unwrap();
        assert!(!user_manager(None));
        assert!(!user_manager(Some(dir.clone().into())));
        std::fs::write(dir.join("systemd/private"), "").unwrap();
        assert!(user_manager(Some(dir.clone().into())));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn panics_and_aborts_are_crashes_but_requested_stops_are_not() {
        let stop = |signal| signal == 15;
        assert!(is_crash(status(101 << 8), false, stop)); // panic exit code
        assert!(is_crash(status(6), false, stop)); // SIGABRT
        assert!(is_crash(status(9), false, stop)); // SIGKILL
        assert!(!is_crash(status(0), false, stop));
        assert!(!is_crash(status(15), false, stop));
        assert!(!is_crash(status(101 << 8), true, stop));
    }
}
