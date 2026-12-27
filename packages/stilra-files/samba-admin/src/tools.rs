//! Fixed external programs with a cleared environment. A failing tool is
//! reported on stderr with its command line, status and own diagnostics, so
//! a failed operation explains itself. Secrets only ever go through stdin.
use std::{
    io::{self, Read},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    time::Duration,
};
use stilra_os_files::permissions::verified_tool;
use stilra_samba_admin::Error;
use stilra_sys_proc::process_output::read_until;

pub(super) const LIMIT: usize = 1024 * 1024;

pub(super) fn command(path: Option<&str>) -> Result<Command, Error> {
    let trusted = verified_tool(Path::new(path.ok_or(Error::Unavailable)?))
        .map_err(|_| Error::Unavailable)?;
    let mut command = Command::new(trusted);
    command
        .env_clear()
        .env("LC_ALL", "C.UTF-8")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

/// `step` names what the helper was doing when the tool failed.
pub(super) fn report(step: &str, command: &str, outcome: &str, stderr: &[u8]) {
    let stderr = String::from_utf8_lossy(stderr);
    let stderr: String = stderr.trim().escape_debug().collect();
    eprintln!("stilra-samba-admin: {step}: `{command}` {outcome}: {stderr}");
}

fn line(command: &Command) -> String {
    let program = Path::new(command.get_program())
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    std::iter::once(program)
        .chain(command.get_args().map(|a| a.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn outcome(status: ExitStatus) -> String {
    status
        .code()
        .map_or_else(|| status.to_string(), |code| format!("exited {code}"))
}

/// Run a prepared command and return its stdout. Stdin is as prepared.
pub(super) fn run(step: &str, command: Command) -> Result<Vec<u8>, Error> {
    let shown = line(&command);
    let deadline = stilra_sys::time::instant() + Duration::from_secs(10);
    let result = read_until(command, deadline, |out| {
        let mut bytes = Vec::new();
        out.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        io::copy(out, &mut io::sink())?;
        Ok(bytes)
    });
    match result {
        Ok((status, bytes, _)) if status.success() && bytes.len() <= LIMIT => Ok(bytes),
        Ok((status, _, stderr)) => {
            let outcome = if status.success() {
                format!("printed more than {LIMIT} bytes")
            } else {
                outcome(status)
            };
            report(step, &shown, &outcome, &stderr);
            Err(Error::Failed)
        }
        Err(error) => {
            report(step, &shown, &format!("could not run ({error})"), &[]);
            Err(Error::Failed)
        }
    }
}

pub(super) fn tool(step: &str, path: Option<&str>, args: &[&str]) -> Result<String, Error> {
    let mut command = command(path)?;
    command.args(args);
    let bytes = run(step, command)?;
    String::from_utf8(bytes).map_err(|_| Error::Failed)
}
