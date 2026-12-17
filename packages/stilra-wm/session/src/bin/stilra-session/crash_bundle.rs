//! Detached crash-report collection after an abnormal compositor exit.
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

/// `stilra report --crash`, as a transient user unit when `unit` is given (it then
/// outlives the session scope), else as a plain child in its own process group.
fn command(program: &OsStr, unit: Option<&str>) -> Command {
    let mut command = match unit {
        Some(unit) => {
            let mut command = Command::new("systemd-run");
            command
                .args(["--user", "--collect", "--quiet"])
                .arg(format!("--unit=stilra-report-{unit}"))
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
        .args(["report", "--crash"])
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

/// Start the report outside the session, never waiting for it. `stilra report --crash`
/// debounces bursts and refuses to run as root; the unit runs at the lowest priority.
pub fn spawn() {
    let program = std::env::var_os("STILRA_CLI")
        .or_else(|| {
            let sibling = std::env::current_exe().ok()?.with_file_name("stilra");
            sibling.is_file().then(|| sibling.into_os_string())
        })
        .unwrap_or_else(|| "stilra".into());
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
            "crash report collection started"
        ),
        Err(error) => stilra_log::event!(
            stilra_log::Level::Warn,
            "crash",
            "crash report not started: {error}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(command: &Command) -> Vec<String> {
        std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|part| part.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn systemd_run_path_escapes_the_session_scope() {
        let argv = argv(&command(OsStr::new("/bin/stilra"), Some("42")));
        assert_eq!(argv[0], "systemd-run");

        for expected in [
            "--user",
            "--collect",
            "--quiet",
            "--unit=stilra-report-42",
            "Nice=19",
            "IOSchedulingClass=idle",
        ] {
            assert!(
                argv.iter().any(|arg| arg == expected),
                "{expected} in {argv:?}"
            );
        }
        assert_eq!(
            &argv[argv.len() - 3..],
            ["/bin/stilra", "report", "--crash"]
        );
    }
}
