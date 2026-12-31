//! pkexec entry point. No passwords, paths, or shell commands.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};
use stilra_sys::peercred::effective_uid;
use stilra_task_manager::actions::{Action, Failure, apply_checked};
use stilra_task_manager::{Key, MAX_TARGETS, Selection, validate_request};

fn main() -> ExitCode {
    if effective_uid() != 0 {
        return ExitCode::FAILURE;
    }
    let Some(_caller) = env::var("PKEXEC_UID")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&uid| uid != 0)
    else {
        return ExitCode::FAILURE;
    };
    let Some((action, keys)) = request(env::args_os().skip(1)) else {
        return ExitCode::FAILURE;
    };
    let results: Vec<_> = keys
        .into_iter()
        .map(|(key, uid)| change(key, uid, action))
        .collect();
    match io::stdout().write_all(&results) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn change(key: Key, uid: u32, action: Action) -> u8 {
    match apply_checked(key, uid, action) {
        Ok(()) => b'+',
        Err(Failure::Other(e)) if e.kind() == io::ErrorKind::NotFound => b'-',
        Err(Failure::Unconfirmed) => b'?',
        Err(_) => b'!',
    }
}

fn request(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<(Action, Vec<Selection>)> {
    let action = match args.next()?.to_str()? {
        "suspend" => Action::Suspend,
        "resume" => Action::Resume,
        "end" => Action::End,
        "force-end" => Action::ForceEnd,
        nice => Action::Priority(nice.parse().ok()?),
    };
    let keys = args
        .take(MAX_TARGETS + 1)
        .map(|arg| {
            let (pid, rest) = arg.to_str()?.split_once(':')?;
            let (start, uid) = rest.split_once(':')?;
            Some((
                Key {
                    pid: pid.parse().ok()?,
                    start_ticks: start.parse().ok()?,
                },
                uid.parse().ok()?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    validate_request(action, &keys).ok()?;
    Some((action, keys))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    #[test]
    fn stale_identity_or_different_owner_cannot_be_reniced_by_the_helper() {
        use stilra_test::KillOnDrop;
        let child = KillOnDrop::spawn(std::process::Command::new("sleep").arg("30")).unwrap();
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.id())).unwrap();
        let (key, _, _) = stilra_task_manager::stat_identity(&stat).unwrap();
        let uid = effective_uid();
        assert_eq!(
            change(
                Key {
                    start_ticks: key.start_ticks + 1,
                    ..key
                },
                uid,
                Action::Priority(10)
            ),
            b'-'
        );
        assert_eq!(change(key, uid.wrapping_add(1), Action::Priority(10)), b'!');
        assert_eq!(change(key, uid, Action::Priority(10)), b'+');
    }

    #[test]
    fn rejects_malformed_or_out_of_scope_batches_before_control() {
        for args in [
            "",
            "-10",
            "-20 42:9:0",
            "shell 42:2:0",
            "end 42:2:0 42:3:0",
            "end 1:2:0",
            "-10 0:9:0",
            "-5 1:4:0",
            "0 9:2:0 -3:5:0",
            "5 9:2:0 4:6:8:9",
            "10 9:2:0 --help",
            "0 4294967295:42:0",
            "5 42:99999999999999999999:0",
        ] {
            assert!(
                request(args.split_whitespace().map(Into::into)).is_none(),
                "{args}"
            );
        }
        for (arg, expected) in [
            ("-10", Action::Priority(-10)),
            ("end", Action::End),
            ("force-end", Action::ForceEnd),
            ("suspend", Action::Suspend),
            ("resume", Action::Resume),
        ] {
            let (action, keys) =
                request([arg, "42:2:0", "33:5:1000"].into_iter().map(Into::into)).unwrap();
            assert_eq!(action, expected);
            assert_eq!(
                keys,
                [
                    (
                        Key {
                            pid: 42,
                            start_ticks: 2
                        },
                        0
                    ),
                    (
                        Key {
                            pid: 33,
                            start_ticks: 5
                        },
                        1000
                    )
                ]
            );
        }
    }
}
