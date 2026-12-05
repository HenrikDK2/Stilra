use std::{
    env,
    ffi::OsStr,
    io,
    os::unix::process::CommandExt,
    process::{Command, ExitCode},
};

use stilra_login::Accounts;

const PROFILE_ENV: &[&str] = &[
    "PATH",
    "XDG_RUNTIME_DIR",
    "XDG_DATA_HOME",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_HOME",
    "XDG_CONFIG_DIRS",
];

fn main() -> ExitCode {
    let _logs = stilra_log::init("stilra-session");

    match launch() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            stilra_log::fatal(error);
            ExitCode::FAILURE
        }
    }
}

fn launch() -> io::Result<()> {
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

    let inherited = PROFILE_ENV
        .iter()
        .copied()
        .chain(["SHELL"].into_iter().filter(|_| shell.is_none()))
        .filter(|name| env::var_os(name).is_some());
    let status = Command::new("timeout")
        .args(["10", "dbus-update-activation-environment", "--systemd"])
        .args(environment.iter().map(|(name, _)| name))
        .args(inherited)
        .envs(environment.iter().copied())
        .status()?;

    if !status.success() {
        return Err(io::Error::other(format!(
            "Stilra could not import the Wayland session environment: {status}"
        )));
    }

    let wm = std::env::current_exe()?.with_file_name("wm");
    stilra_log::info!(
        "startup",
        backend = "kms",
        display = display,
        binary = wm,
        "starting compositor"
    );
    stilra_log::flush();

    Err(Command::new(wm)
        .args(["--backend", "kms", "--socket", &display])
        .envs(environment)
        .exec())
}
