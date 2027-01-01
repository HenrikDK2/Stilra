//! Run only the installed, root-owned process helper through the system agent.
use crate::Action;
use std::{
    io,
    path::Path,
    process::{Output, Stdio},
};
use stilra_os::permissions::{pkexec, verified_tool};
use stilra_task_manager::Selection;

const UNAVAILABLE: &str = "Process helper unavailable · Check installation";
const AUTH_FAILED: &str = "Authorization failed · Check Polkit";

pub(super) fn authorize(action: Action, keys: &[Selection]) -> io::Result<Vec<io::Result<()>>> {
    stilra_task_manager::validate_request(action, keys)?;
    let path =
        option_env!("STILRA_PRIORITY_HELPER").ok_or_else(|| io::Error::other(UNAVAILABLE))?;
    let helper = installed_helper(Path::new(path)).map_err(|_| io::Error::other(UNAVAILABLE))?;
    let output = pkexec()
        .ok_or_else(|| io::Error::other("Polkit unavailable · Check pkexec"))?
        .arg(helper)
        .arg(match action {
            Action::Priority(nice) => nice.to_string(),
            Action::End => "end".into(),
            Action::ForceEnd => "force-end".into(),
            Action::Suspend => "suspend".into(),
            Action::Resume => "resume".into(),
        })
        .args(
            keys.iter()
                .map(|(k, uid)| format!("{}:{}:{uid}", k.pid, k.start_ticks)),
        )
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| io::Error::other("Cannot start Polkit"))?;
    results(output, keys.len())
}

fn installed_helper(path: &Path) -> io::Result<std::path::PathBuf> {
    if !path.is_absolute() || !path.ends_with("libexec/stilra-priority") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    verified_tool(path)
}

fn results(output: Output, count: usize) -> io::Result<Vec<io::Result<()>>> {
    match output.status.code() {
        Some(126) => {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Authorization cancelled",
            ));
        }
        Some(127) => return Err(io::Error::other(AUTH_FAILED)),
        Some(0) if output.stdout.len() == count => (),
        _ => {
            return Err(io::Error::other("Process helper failed · Refresh to check"));
        }
    }
    output
        .stdout
        .into_iter()
        .map(|status| match status {
            b'+' => Ok(Ok(())),
            b'-' => Ok(Err(io::Error::other("Process exited or changed"))),
            b'?' => Ok(Err(io::Error::other(
                "Priority unconfirmed · Refresh to check",
            ))),
            b'!' => Ok(Err(io::Error::other("Process change refused"))),
            _ => Err(io::ErrorKind::InvalidData.into()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    use std::{os::unix::process::ExitStatusExt, process::ExitStatus};

    #[test]
    fn helper_path_must_be_absolute_and_trusted() {
        assert!(installed_helper(Path::new("libexec/stilra-priority")).is_err());
        assert!(installed_helper(Path::new("/usr/bin/true")).is_err());
        let sandbox = stilra_test::Sandbox::new("priority");
        let directory = sandbox.create_dir("libexec");
        // Writable by anyone, whoever owns the sandbox: a runner that is root owns it too.
        std::fs::set_permissions(
            &directory,
            std::os::unix::fs::PermissionsExt::from_mode(0o777),
        )
        .unwrap();
        let path = directory.join("stilra-priority");
        std::fs::write(&path, b"untrusted").unwrap();
        assert!(installed_helper(&path).is_err());
    }

    fn reply(code: i32, statuses: &[u8]) -> Output {
        Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: statuses.into(),
            stderr: Vec::new(),
        }
    }

    #[test]
    fn cancellation_denial_and_malformed_replies_never_credit_success() {
        assert_eq!(
            results(reply(126, b"+"), 1).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        assert!(
            results(reply(127, b"+"), 1)
                .unwrap_err()
                .to_string()
                .contains("Authorization failed")
        );
        for output in [
            reply(1, b"+"),
            reply(0, b"++"),
            reply(0, b"x"),
            reply(0, b""),
        ] {
            assert!(results(output, 1).is_err());
        }
        let mixed = results(reply(0, b"+-!"), 3).unwrap();
        assert!(mixed[0].is_ok());
        assert!(mixed[1].is_err());
        assert!(mixed[2].is_err());
    }
}
