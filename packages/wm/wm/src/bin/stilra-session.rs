use std::{
    env,
    ffi::OsStr,
    io,
    os::unix::process::ExitStatusExt,
    process::{Command, ExitCode, ExitStatus},
};

use stilra_login::Accounts;
use stilra_sys::event::SignalWatch;

const SHUTDOWN_GRACE_NS: u64 = 3_000_000_000;
const SESSION_TARGET: &str = "stilra-session.target";
const PROFILE_ENV: &[&str] = &[
    "PATH",
    "XDG_RUNTIME_DIR",
    "XDG_DATA_HOME",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_HOME",
    "XDG_CONFIG_DIRS",
    "STILRA_PROFILE",
    "STILRA_PROFILE_RING_MIB",
];

fn main() -> ExitCode {
    let signals = SignalWatch::new();
    let _logs = stilra_log::init_session("stilra-session");

    match signals.and_then(launch) {
        Ok(status) => {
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

fn launch(mut signals: SignalWatch) -> io::Result<ExitStatus> {
    let backend = match env::var_os("STILRA_SESSION_BACKEND").as_deref() {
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

    let theme = stilra_config::Theme::load(None);
    let gtk_default = theme.prefers_dark().then_some("Adwaita:dark");
    let toolkit_overrides = [
        ("GTK_THEME", gtk_default),
        ("QT_QPA_PLATFORMTHEME", Some("xdgdesktopportal")),
    ]
    .map(|(name, default)| (name, env::var_os(name).or_else(|| default.map(Into::into))));

    for (name, value) in &toolkit_overrides {
        if let Some(value) = value.as_deref() {
            environment.push((name, value));
        }
    }

    let inherited = PROFILE_ENV
        .iter()
        .copied()
        .chain(["SHELL"].into_iter().filter(|_| shell.is_none()))
        .filter(|name| env::var_os(name).is_some());
    let imported: Vec<_> = environment
        .iter()
        .map(|&(name, _)| name)
        .chain(inherited)
        .collect();
    let result = run(&mut signals, backend, &display, &environment, &imported);
    teardown(&signals, &imported);

    result
}

fn run(
    signals: &mut SignalWatch,
    backend: &str,
    display: &str,
    environment: &[(&str, &OsStr)],
    imported: &[&str],
) -> io::Result<ExitStatus> {
    let mut import = helper_command("dbus-update-activation-environment");
    import
        .arg("--systemd")
        .args(imported)
        .envs(environment.iter().copied());
    signals.restore_in_child(&mut import);
    let status = signals.wait_child(import.spawn()?, SHUTDOWN_GRACE_NS)?;

    if !status.success() {
        return Err(io::Error::other(format!(
            "Stilra could not import the Wayland session environment: {status}"
        )));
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

    let wm = std::env::current_exe()?.with_file_name("wm");
    stilra_log::info!(
        "startup",
        backend = backend,
        display = display,
        binary = wm,
        "starting compositor"
    );
    stilra_log::flush();

    let mut compositor = Command::new(wm);
    compositor
        .args(["--backend", backend, "--socket", display])
        .envs(environment.iter().copied());
    if backend == "headless" {
        if let Some(renderer) = env::var_os("STILRA_HEADLESS_RENDERER") {
            compositor.arg("--renderer").arg(renderer);
        }

        if let Some(size) = env::var_os("STILRA_HEADLESS_SIZE") {
            compositor.arg("--size").arg(size);
        }

        if let Some(outputs) = env::var_os("STILRA_HEADLESS_OUTPUTS") {
            compositor.arg("--outputs").arg(outputs);
        }

        if let Some(trace) = env::var_os("WM_TEST_KMS_TRACE") {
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

    signals.wait_child(compositor.spawn()?, SHUTDOWN_GRACE_NS)
}

fn teardown(signals: &SignalWatch, imported: &[&str]) {
    cleanup(
        signals,
        "systemctl",
        ["--user", "stop", SESSION_TARGET, "graphical-session.target"],
    );
    // D-Bus activation can overwrite entries with empty values but cannot remove them.
    let empty = imported.iter().map(|name| format!("{name}="));
    cleanup(signals, "dbus-update-activation-environment", empty);
    cleanup(
        signals,
        "systemctl",
        ["--user", "unset-environment"]
            .into_iter()
            .chain(imported.iter().copied()),
    );
}

fn cleanup(
    signals: &SignalWatch,
    helper: &str,
    args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
) {
    let mut command = helper_command(helper);
    command.args(args);
    signals.restore_in_child(&mut command);

    match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => stilra_log::warn!("cleanup", helper = helper, "exited with {status}"),
        Err(error) => stilra_log::warn!("cleanup", helper = helper, "{error}"),
    }
}

fn helper_command(helper: &str) -> Command {
    let mut command = Command::new("timeout");
    command.args(["-k", "1", "10", helper]);

    command
}
