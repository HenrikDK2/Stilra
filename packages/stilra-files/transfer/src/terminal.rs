//! A terminal launches Files in a dedicated mode with an exact argument vector.
//! The selected file never becomes shell code or a terminal option.

use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, IsTerminal},
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

use stilra_desktop_entries::Launch;
use stilra_file_uri as file_uri;
use stilra_os_files::{mountinfo, permissions::verified_tool};
use stilra_sys::event::SignalWatch;

use files_core::Stamp;

#[cfg(test)]
mod tests;

pub const COMMAND: &str = "--run-in-terminal";

/// The menu probe and terminal helper must agree. Neither grants permissions.
pub fn stamp(path: &Path) -> Option<Stamp> {
    let source = fs::read("/proc/self/mountinfo").ok()?;
    let mounts: Vec<_> = mountinfo::parse(&source).collect();
    if !files_devices::sharing::local(path, &mounts, &[])
        || crate::trash::contains(path)
        || files_thumb::launcher::is_launcher(path)
        || path.canonicalize().ok()? != path
    {
        return None;
    }
    let item = path.symlink_metadata().ok()?;
    (item.is_file() && item.mode() & 0o111 != 0).then(|| Stamp::from(&item))
}

fn key(stamp: Stamp) -> String {
    let (device, inode) = stamp.identity();
    let (mtime, modified) = stamp.modified();
    let (ctime, changed) = stamp.changed();
    format!(
        "{device}:{inode}:{}:{mtime}:{modified}:{ctime}:{changed}",
        stamp.size()
    )
}

pub fn prepare(terminal: &[String], path: &Path, stamp: Stamp) -> io::Result<Launch> {
    let Some(launch) = Launch::from_argv(terminal) else {
        return Err(io::Error::other("No terminal is configured"));
    };
    let program = Path::new(&terminal[0])
        .file_name()
        .and_then(|name| name.to_str());
    let launch = match program {
        _ if terminal
            .last()
            .is_some_and(|arg| matches!(arg.as_str(), "-e" | "-x" | "--" | "--execute")) =>
        {
            launch
        }
        Some("wezterm" | "wezterm-gui") if terminal.iter().any(|arg| arg == "start") => {
            launch.arg("--")
        }
        Some("gnome-terminal" | "kgx" | "kitty") => launch.arg("--"),
        Some("xfce4-terminal" | "mate-terminal") => launch.arg("-x"),
        Some("wezterm" | "wezterm-gui") => launch.args(["start", "--"]),
        _ => launch.arg("-e"),
    };
    // Some terminals require UTF-8 argv. A local file URI preserves even
    // non-UTF-8 Unix names in a single argument with no quoting convention.
    Ok(launch
        .arg(env::current_exe()?)
        .arg(COMMAND)
        .arg(key(stamp))
        .arg(file_uri::encode(path)))
}

fn checked_file(path: &Path, expected: &str) -> io::Result<()> {
    if !stamp(path).is_some_and(|actual| key(actual) == expected) {
        return Err(io::Error::other(
            "The file changed or is no longer a local executable",
        ));
    }
    Ok(())
}

fn execute(path: &Path, expected: &str) -> io::Result<ExitStatus> {
    checked_file(path, expected)?;
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Expected an absolute file path"))?;
    env::set_current_dir(dir)?;
    let mut command = Command::new(path);
    command.env("PWD", dir);
    // Ctrl+C goes to both foreground processes. Deliver it to the program,
    // then consume the helper's copy before returning to an interactive shell.
    let mut signals = SignalWatch::shutdown_only()?;
    signals.restore_in_child(&mut command);
    let status = command.status();
    while signals.read()?.is_some() {}
    status
}

fn shell() -> PathBuf {
    env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|path| {
            matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("sh" | "bash" | "dash" | "zsh" | "fish" | "ksh" | "tcsh" | "nu" | "yash")
            )
        })
        .and_then(|path| verified_tool(&path).ok())
        .unwrap_or_else(|| "/bin/sh".into())
}

fn prompt(shell: &Path) -> io::Error {
    let mut command = Command::new(shell);
    if let Ok(dir) = env::current_dir() {
        command.env("PWD", dir);
    }
    command.arg("-i").exec()
}

/// Invoked only by the explicit terminal launch. Require a real terminal and
/// an exact argument pair before considering any request.
pub fn run(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let invalid = || io::Error::other("Expected a Files terminal request");
    let expected = args
        .next()
        .and_then(|a| a.into_string().ok())
        .ok_or_else(invalid)?;
    let path = args
        .next()
        .and_then(|a| file_uri::decode(a.to_str()?))
        .ok_or_else(invalid)?;
    if args.next().is_some() || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(invalid());
    }
    let result = execute(&path, &expected);
    // Closing the emulator also ends the foreground command. Do not start
    // a new shell when its controlling terminal has already gone away.
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Ok(());
    }
    match result {
        Ok(status) => eprintln!("\nProgram finished ({status})."),
        Err(error) => eprintln!("\nCould not run program: {error}"),
    }
    let preferred = shell();
    let error = prompt(&preferred);
    if preferred == Path::new("/bin/sh") {
        return Err(error);
    }
    Err(prompt(Path::new("/bin/sh")))
}
