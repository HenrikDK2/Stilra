use std::{
    io,
    os::unix::process::CommandExt,
    process::{Command, ExitCode},
};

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
    let display = format!("wayland-stilra-{}", std::process::id());
    let environment = [
        ("XDG_SESSION_TYPE", "wayland"),
        ("XDG_CURRENT_DESKTOP", "wm"),
        ("XDG_SESSION_DESKTOP", "stilra"),
        ("WAYLAND_DISPLAY", display.as_str()),
        ("NIXOS_OZONE_WL", "1"),
        ("ELECTRON_OZONE_PLATFORM_HINT", "auto"),
    ];
    let status = Command::new("timeout")
        .args(["10", "dbus-update-activation-environment", "--systemd"])
        .args(environment.iter().map(|(name, _)| name))
        .envs(environment)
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
