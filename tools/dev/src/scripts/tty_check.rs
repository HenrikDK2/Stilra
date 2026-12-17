//! `stilra-dev tty-check`: the live KMS run of `tools/scripts/dev/tty-check`.
//!
//! The VT check itself lives in the compositor's `--dry-run` preflight. Here: the environment
//! refusals, the dry run, then a traced run whose log tail is shown on failure.

use crate::common::{Result, repo};
use std::fs::{self, DirBuilder};
use std::io::IsTerminal;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const TAIL: usize = 20;

/// What the host looks like before the run.
struct Host {
    graphical: bool,
    stdin_tty: bool,
    sysrq: Option<String>,
    sshd_active: bool,
}

/// The first refusal, in the order the script checked.
fn refusal(host: &Host) -> Option<&'static str> {
    if host.graphical {
        Some("start from a text login outside the graphical session")
    } else if !host.stdin_tty {
        Some("stdin must be the foreground text VT")
    } else if host.sysrq.as_deref().map(str::trim) != Some("1") {
        Some("enable SysRq with sudo sysctl -w kernel.sysrq=1")
    } else if !host.sshd_active {
        Some("start sshd and confirm a login from a second device")
    } else {
        None
    }
}

/// A graphical session: a display variable is set, or the session type is not `tty`.
fn is_graphical(var: impl Fn(&str) -> Option<String>) -> bool {
    let set = |name: &str| var(name).is_some_and(|value| !value.is_empty());
    let session = var("XDG_SESSION_TYPE").filter(|value| !value.is_empty());

    set("DISPLAY")
        || set("WAYLAND_DISPLAY")
        || set("WAYLAND_SOCKET")
        || session.is_some_and(|value| value != "tty")
}

/// The last `count` lines of `text`.
fn tail(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

fn host() -> Host {
    Host {
        graphical: is_graphical(|name| std::env::var(name).ok()),
        stdin_tty: std::io::stdin().is_terminal(),
        sysrq: fs::read_to_string("/proc/sys/kernel/sysrq").ok(),
        sshd_active: Command::new("systemctl")
            .args(["is-active", "--quiet", "sshd"])
            .status()
            .is_ok_and(|status| status.success()),
    }
}

fn wm(args: &[String]) -> Command {
    let mut command = Command::new("cargo");
    command.env("CARGO_RESOLVER_FEATURE_UNIFICATION", "package");
    command
        .args([
            "run",
            "--locked",
            "--release",
            "-p",
            "stilra-wm",
            "--",
            "--backend",
            "kms",
        ])
        .args(args)
        .current_dir(repo::root());
    command
}

/// A fresh private directory below `runtime`, like `mktemp -d`.
fn log_dir(runtime: &Path) -> Result<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.subsec_nanos());

    for attempt in 0..100 {
        let dir = runtime.join(format!("wm-tty.{}{nanos:x}{attempt}", std::process::id()));

        match DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("tty-check: {}: {error}", dir.display())),
        }
    }

    Err("tty-check: no free log directory".into())
}

fn exit_code(status: std::process::ExitStatus) -> ExitCode {
    ExitCode::from(
        status
            .code()
            .map_or(1, |code| u8::try_from(code).unwrap_or(1)),
    )
}

fn body(args: &[String]) -> Result<ExitCode> {
    if args.iter().any(|arg| arg == "--dry-run") {
        let error = wm(args).exec();
        return Err(format!("tty-check: cargo: {error}"));
    }

    if let Some(message) = refusal(&host()) {
        return Err(format!("tty-check: {message}"));
    }

    let dry = wm(&[&["--dry-run".to_string()], args].concat())
        .status()
        .map_err(|error| format!("tty-check: cargo: {error}"))?;

    if !dry.success() {
        return Ok(exit_code(dry));
    }

    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|value| !value.is_empty())
        .ok_or("tty-check: XDG_RUNTIME_DIR: log in on a free text VT")?;
    let dir = log_dir(Path::new(&runtime))?;
    println!("Trace and log directory: {}", dir.display());
    let log = dir.join("log");
    let file = fs::File::create(&log).map_err(|error| format!("tty-check: {error}"))?;
    let status = wm(&["--trace".into(), dir.join("trace").display().to_string()])
        .args(args)
        .env("XDG_STATE_HOME", dir.join("state"))
        .env_remove("STILRA_LOG_DIR")
        .stdout(file.try_clone().map_err(|error| error.to_string())?)
        .stderr(file)
        .stdin(Stdio::inherit())
        .status()
        .map_err(|error| format!("tty-check: cargo: {error}"))?;

    if !status.success() {
        let text = fs::read(&log).unwrap_or_default();
        eprintln!("{}", tail(&String::from_utf8_lossy(&text), TAIL));
    }

    Ok(exit_code(status))
}

pub fn run(args: &[String]) -> ExitCode {
    body(args).unwrap_or_else(|message| {
        eprintln!("{message}");
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Host {
        Host {
            graphical: false,
            stdin_tty: true,
            sysrq: Some("1\n".into()),
            sshd_active: true,
        }
    }

    #[test]
    fn refusals_keep_their_order_and_text() {
        assert_eq!(refusal(&ready()), None);
        let mut host = ready();
        host.sshd_active = false;
        assert!(refusal(&host).unwrap().starts_with("start sshd"));
        host.sysrq = Some("0\n".into());
        assert!(refusal(&host).unwrap().starts_with("enable SysRq"));
        host.sysrq = None;
        assert!(refusal(&host).unwrap().starts_with("enable SysRq"));
        host.stdin_tty = false;
        assert_eq!(refusal(&host), Some("stdin must be the foreground text VT"));
        host.graphical = true;
        assert!(
            refusal(&host)
                .unwrap()
                .starts_with("start from a text login")
        );
    }

    #[test]
    fn graphical_session_is_any_display_variable_or_a_non_tty_type() {
        let with = |pairs: &'static [(&str, &str)]| {
            is_graphical(move |name| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_string())
            })
        };
        assert!(!with(&[]));
        assert!(!with(&[("XDG_SESSION_TYPE", "tty"), ("DISPLAY", "")]));
        assert!(!with(&[("XDG_SESSION_TYPE", "")]));
        assert!(with(&[("DISPLAY", ":0")]));
        assert!(with(&[("WAYLAND_SOCKET", "3")]));
        assert!(with(&[("XDG_SESSION_TYPE", "wayland")]));
    }

    #[test]
    fn failure_shows_only_the_log_tail() {
        let text = (1..=30)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(tail(&text, 20).lines().next(), Some("11"));
        assert_eq!(tail("a\nb", 20), "a\nb");
        assert_eq!(tail("", 20), "");
    }

    #[test]
    fn log_directories_are_private_and_unique() {
        let root = crate::common::testing::TempDir::new("tty-check");
        let first = log_dir(root.path()).unwrap();
        let second = log_dir(root.path()).unwrap();
        assert_ne!(first, second);
        let mode =
            std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&first).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o700);
    }
}
