#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
use std::{
    env,
    ffi::{OsStr, OsString},
    io::{self, Read, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::{ffi::OsStrExt, net::UnixStream, process::ExitStatusExt},
    },
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
};

mod compositor;
mod crash_bundle;
mod exit_cause;
mod teardown;

use compositor::Compositor;
use stilra_login::Accounts;
use stilra_sys::event::{Poll, SignalEvent, SignalWatch};
use teardown::{helper_command, teardown};

const SHUTDOWN_GRACE_NS: u64 = 3_000_000_000;
const SESSION_TARGET: &str = "stilra-session.target";
const X11_ENV: [&str; 2] = ["DISPLAY", "XAUTHORITY"];
const PROFILE_ENV: &[&str] = &[
    "PATH",
    "XDG_RUNTIME_DIR",
    "XDG_DATA_HOME",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_HOME",
    "XDG_CONFIG_DIRS",
    // The Settings portal advertises dark mode. Forcing GTK_THEME replaces libadwaita's CSS.
    "GTK_THEME",
    "STILRA_PROFILE",
    "STILRA_PROFILE_RING_MIB",
];

fn main() -> ExitCode {
    let signals = SignalWatch::new();
    let _logs = stilra_log::init_session("stilra-session");

    // Logs live seven days; whatever is older goes before this session writes more.
    if let Some(dir) = stilra_log::directory() {
        wm_session::report::logs::prune(&dir, std::time::SystemTime::now());
    }

    match signals.and_then(launch) {
        Ok((status, killed, crashed)) => {
            if crashed {
                // Detached, low priority, after the exit is known: never delays a restart.
                crash_bundle::spawn();
            }

            if let Some(cause) = killed {
                // SIGKILL leaves no log in the compositor: record the cause here.
                stilra_log::fatal(format_args!(
                    "compositor ended by SIGKILL without a shutdown request: {}",
                    cause.hint()
                ));
            }

            let signal = status.signal();
            let code = status
                .code()
                .unwrap_or_else(|| 128 + signal.unwrap_or_default());

            let level = if status.success() || signal.is_some_and(SignalWatch::is_stop_signal) {
                stilra_log::Level::Info
            } else {
                stilra_log::Level::Warn
            };
            stilra_log::event!(
                level,
                "session",
                exit_code = code,
                signal = signal,
                "session exited: {status}"
            );

            ExitCode::from(code as u8)
        }
        Err(error) => {
            stilra_log::fatal(error);
            ExitCode::FAILURE
        }
    }
}

/// The compositor's exit status, and the cause when it was killed without being asked to stop.
fn launch(mut signals: SignalWatch) -> io::Result<(ExitStatus, Option<exit_cause::Cause>, bool)> {
    let watch = exit_cause::Watch::start();
    let status = launch_session(&mut signals)?;
    let stopped = signals.stop_requested();
    let killed = exit_cause::unexpected_kill(status.signal(), stopped).then(|| watch.cause());
    let crashed = crash_bundle::is_crash(status, stopped, SignalWatch::is_stop_signal);

    Ok((status, killed, crashed))
}

fn launch_session(signals: &mut SignalWatch) -> io::Result<ExitStatus> {
    let backend = match stilra_sys::test_var!("STILRA_SESSION_BACKEND").as_deref() {
        None => "kms",
        Some(value) if value == "kms" => "kms",
        Some(value) if value == "headless" => "headless",
        _ => return Err(io::Error::other("expected kms or headless session backend")),
    };

    let accounts = Accounts::local().ok();
    let user = env::var("LOGNAME").or_else(|_| env::var("USER")).ok();
    let shell = accounts
        .as_ref()
        .zip(user.as_deref())
        .and_then(|(accounts, user)| accounts.shell(user));

    let display = format!("wayland-stilra-{}", std::process::id());
    let cursor_theme = std::env::var("XCURSOR_THEME")
        .ok()
        .filter(|theme| !theme.is_empty())
        .unwrap_or_else(|| "Sunity-cursors".to_owned());
    let cursor_size = std::env::var("XCURSOR_SIZE")
        .ok()
        .and_then(|size| size.parse::<u32>().ok())
        .unwrap_or(24)
        .max(1)
        .to_string();
    let cursor_path = std::env::var("XCURSOR_PATH").ok();
    let mut environment: Vec<_> = [
        stilra_log::SESSION_MARKER,
        ("XDG_SESSION_TYPE", "wayland"),
        ("XDG_CURRENT_DESKTOP", "wm"),
        ("XDG_SESSION_DESKTOP", "stilra"),
        ("WAYLAND_DISPLAY", display.as_str()),
        ("NIXOS_OZONE_WL", "1"),
        ("ELECTRON_OZONE_PLATFORM_HINT", "auto"),
        ("XCURSOR_THEME", cursor_theme.as_str()),
        ("XCURSOR_SIZE", cursor_size.as_str()),
    ]
    .into_iter()
    .map(|(name, value)| (name, OsStr::new(value)))
    .collect();

    if let Some(path) = cursor_path.as_deref() {
        environment.push(("XCURSOR_PATH", OsStr::new(path)));
    }

    if let Some(shell) = shell {
        environment.push(("SHELL", shell.as_os_str()));
    }

    let qt_theme = env::var_os("QT_QPA_PLATFORMTHEME").unwrap_or_else(|| "xdgdesktopportal".into());
    environment.push(("QT_QPA_PLATFORMTHEME", qt_theme.as_os_str()));

    let inherited = PROFILE_ENV
        .iter()
        .copied()
        .chain(["SHELL"].into_iter().filter(|_| shell.is_none()))
        .filter(|name| env::var_os(name).is_some());
    let imported: Vec<_> = environment
        .iter()
        .map(|&(name, _)| name)
        .chain(inherited)
        .chain(X11_ENV)
        .collect();
    let result = run(signals, backend, &display, &environment, &imported);
    teardown(signals, &imported);

    result
}

fn activate(
    signals: &mut SignalWatch,
    environment: &[(&str, &OsStr)],
    imported: &[&str],
    x11: &[OsString; 2],
    ready: &mut UnixStream,
) -> io::Result<()> {
    let mut import = helper_command("dbus-update-activation-environment");
    import
        .arg("--systemd")
        .args(imported)
        .envs(environment.iter().copied())
        .envs(X11_ENV.into_iter().zip(x11));
    signals.restore_in_child(&mut import);
    let status = signals.wait_child(import.spawn()?, SHUTDOWN_GRACE_NS)?;

    if !status.success() {
        return Err(io::Error::other(format!(
            "Stilra could not import the Wayland session environment: {status}"
        )));
    }

    // Autostarted programs wait for this: services they activate now see the display.
    if let Err(error) = ready.write_all(b"\n") {
        stilra_log::info!("session", "compositor gone, waiting reports why: {error}");
    }

    let mut start = helper_command("systemctl");
    start.args(["--user", "start", SESSION_TARGET]);
    signals.restore_in_child(&mut start);
    let status = signals.wait_child(start.spawn()?, SHUTDOWN_GRACE_NS)?;

    if !status.success() {
        return Err(io::Error::other(format!(
            "Stilra could not start the graphical session target: {status}"
        )));
    }

    Ok(())
}

fn run(
    signals: &mut SignalWatch,
    backend: &str,
    display: &str,
    environment: &[(&str, &OsStr)],
    imported: &[&str],
) -> io::Result<ExitStatus> {
    let (mut ready, notify) = UnixStream::pair()?;
    let wm = Compositor::resolve()?;
    stilra_log::info!(
        "startup",
        backend = backend,
        display = display,
        binary = wm.path.display(),
        variant = wm.variant(),
        "starting compositor"
    );
    stilra_log::flush();

    let mut compositor = Command::new(&wm.path);
    compositor
        .args(["--backend", backend, "--socket", display])
        .stdin(Stdio::from(OwnedFd::from(notify)))
        .env("STILRA_SESSION_READY", "1")
        .envs(environment.iter().copied());
    if backend == "headless" {
        if let Some(renderer) = stilra_sys::test_var!("STILRA_HEADLESS_RENDERER") {
            compositor.arg("--renderer").arg(renderer);
        }

        if let Some(size) = stilra_sys::test_var!("STILRA_HEADLESS_SIZE") {
            compositor.arg("--size").arg(size);
        }

        if let Some(outputs) = stilra_sys::test_var!("STILRA_HEADLESS_OUTPUTS") {
            compositor.arg("--outputs").arg(outputs);
        }

        if let Some(trace) = stilra_sys::test_var!("WM_TEST_KMS_TRACE") {
            compositor
                .args([
                    "--planes",
                    "tiled",
                    "--kms-fake",
                    "clock",
                    "--vrr",
                    "off",
                    "--trace",
                ])
                .arg(trace);
        }
    }

    signals.restore_in_child(&mut compositor);

    let mut child = compositor.spawn().map_err(|error| wm.failed(error))?;
    drop(compositor);
    let startup = receive_display(signals, &mut ready, &mut child).and_then(|x11| {
        let Some(x11) = x11 else { return Ok(false) };
        activate(signals, environment, imported, &x11, &mut ready)?;
        writeln!(io::stdout().lock(), "{display}")?;

        Ok(true)
    });

    match startup {
        Ok(true) => signals.wait_child(child, SHUTDOWN_GRACE_NS),
        Ok(false) => signals.stop_child(child, SHUTDOWN_GRACE_NS),
        Err(error) => {
            if let Err(stop) = signals.stop_child(child, SHUTDOWN_GRACE_NS) {
                stilra_log::warn!("session", "compositor not stopped: {stop}");
            }
            Err(error)
        }
    }
}

fn display_line(line: &[u8]) -> io::Result<[OsString; 2]> {
    if line.is_empty() {
        return Ok(Default::default());
    }

    let separator = line
        .iter()
        .position(|&byte| byte == 0)
        .ok_or_else(|| io::Error::other("invalid compositor display notification"))?;

    Ok([&line[..separator], &line[separator + 1..]].map(|value| OsStr::from_bytes(value).into()))
}

fn receive_display(
    signals: &mut SignalWatch,
    ready: &mut UnixStream,
    child: &mut Child,
) -> io::Result<Option<[OsString; 2]>> {
    const SIGNAL: u64 = 0;
    const READY: u64 = 1;
    let poll = Poll::new()?;
    poll.watch(signals.as_fd(), SIGNAL)?;
    poll.watch(ready.as_fd(), READY)?;

    // One line: empty without X11, else the display and its authority file.
    let mut line = Vec::new();

    while child.try_wait()?.is_none() {
        if poll.wait()? == READY {
            let mut buffer = [0; 1024];
            let size = ready.read(&mut buffer)?;
            line.extend_from_slice(&buffer[..size]);

            if size == 0 {
                // The compositor is ending; its exit follows as a signal.
                poll.unwatch(ready.as_fd())?;
            } else if let Some(line) = line.strip_suffix(b"\n") {
                return display_line(line).map(Some);
            }

            continue;
        }

        if signals.read()? == Some(SignalEvent::Stop) {
            break;
        }
    }

    Ok(None)
}
