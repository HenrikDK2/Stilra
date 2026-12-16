//! Argument-safe invocation inside the selected revision's own Nix environment.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

const KEEP: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "TERM",
    "XDG_RUNTIME_DIR",
    "SSH_AUTH_SOCK",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "NIX_SSL_CERT_FILE",
];

pub(super) fn stress(
    worktree: &Path,
    args: &[String],
    output: &str,
    profile: &str,
    environment: Option<&Path>,
) -> Command {
    if let Some(script) = environment {
        return cached(worktree, args, output, profile, script);
    }
    let mut command = Command::new("nix");
    command
        .current_dir(worktree)
        .args(["develop", ".", "--no-update-lock-file", "-i"])
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("STILRA_DEV_ENV");
    // -i / -k work both before and after Nix renamed their long forms in 2.25.
    // Authentication and proxies stay available to Nix itself and the target shell.
    for name in KEEP {
        if std::env::var_os(name).is_some() {
            command.args(["-k", name]);
        }
    }
    command.args([
        "--command",
        "bash",
        "-c",
        "umask 077; exec \"$@\"",
        "bench-stress-ref",
        "env",
        "CARGO_TARGET_DIR=.target",
        &format!("STILRA_BENCH_PROFILE={profile}"),
        "just",
        "bench-stress",
    ]);
    command.args(args).args(["--out", output]);
    command
}

/// The same isolated shell, entered by sourcing the cached `nix print-dev-env` script.
fn cached(worktree: &Path, args: &[String], output: &str, profile: &str, script: &Path) -> Command {
    let mut command = Command::new("bash");
    command.current_dir(worktree).env_clear();
    for name in KEEP {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .args([
            "-c",
            "umask 077; source \"$1\"; shift; exec \"$@\"",
            "bench-stress-ref",
        ])
        .arg(script)
        .args([
            "env",
            "CARGO_TARGET_DIR=.target",
            &format!("STILRA_BENCH_PROFILE={profile}"),
            "just",
            "bench-stress",
        ])
        .args(args)
        .args(["--out", output]);
    command
}

pub(super) fn argv(command: &Command) -> Vec<String> {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

/// Both streams share one file offset; no pipe can fill during a long release build.
pub(super) fn logged(command: &mut Command, path: &Path) -> io::Result<ExitStatus> {
    let mut file = File::create(path)?;
    let result = command
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file.try_clone()?)
        .status();
    if let Err(error) = &result {
        writeln!(file, "cannot execute {command:?}: {error}")?;
    }
    result
}

pub(super) fn print_failure_tail(index: usize, name: &str, path: &Path) {
    if let Ok(metadata) = path.symlink_metadata()
        && metadata.is_file()
        && let Ok(tail) = failure_tail(path)
        && !tail.is_empty()
    {
        eprintln!("stress: failed run {index} {name} tail:\n{tail}");
    }
}

fn failure_tail(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(32 * 1024)))?;
    let mut bytes = Vec::new();
    file.take(32 * 1024).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<_> = text.lines().collect();
    Ok(lines[lines.len().saturating_sub(24)..].join("\n"))
}

pub(super) fn git(root: &Path, args: &[&str], log: &Path) -> io::Result<String> {
    let mut file = OpenOptions::new().create(true).append(true).open(log)?;
    writeln!(file, "git {args:?}")?;
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .stdin(Stdio::null())
        .output()?;
    file.write_all(&output.stdout)?;
    file.write_all(&output.stderr)?;
    writeln!(file, "status: {}", output.status)?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "git {args:?}: {} ({})",
            String::from_utf8_lossy(&output.stderr).trim(),
            output.status
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}
