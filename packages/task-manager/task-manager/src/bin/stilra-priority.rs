//! pkexec entry point. No signal operations, passwords, paths, or shell commands.
#![forbid(unsafe_code)]
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};
use stilra_sys::{peercred::effective_uid, scheduling::set_thread_nice};
use stilra_task_manager::{Key, MAX_TARGETS, Target, validate_request};

fn main() -> ExitCode {
    if effective_uid() != 0 {
        return ExitCode::FAILURE;
    }
    let Some(uid) = env::var("PKEXEC_UID")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&uid| uid != 0)
    else {
        return ExitCode::FAILURE;
    };
    let Some((nice, keys)) = request(env::args_os().skip(1)) else {
        return ExitCode::FAILURE;
    };
    let results: Vec<_> = keys.into_iter().map(|key| change(key, uid, nice)).collect();
    match io::stdout().write_all(&results) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn change(key: Key, uid: u32, nice: i32) -> u8 {
    let target = match Target::open(key, uid).and_then(|target| {
        target.check()?;
        Ok(target)
    }) {
        Ok(target) => target,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return b'-',
        Err(_) => return b'!',
    };
    // Linux setpriority only accepts a numeric TID. A PID or credential
    // change in this tiny interval cannot be prevented or safely undone.
    if set_thread_nice(key.pid, nice).is_err() {
        return b'!';
    }
    if target.check().is_err() {
        return b'?';
    }
    b'+'
}

fn request(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<(i32, Vec<Key>)> {
    let nice = args.next()?.to_str()?.parse().ok()?;
    let keys = args
        .take(MAX_TARGETS + 1)
        .map(|arg| {
            let (pid, start) = arg.to_str()?.split_once(':')?;
            Some(Key {
                pid: pid.parse().ok()?,
                start_ticks: start.parse().ok()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    validate_request(nice, &keys).ok()?;
    Some((nice, keys))
}

#[cfg(test)]
mod tests {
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
                10
            ),
            b'-'
        );
        assert_eq!(change(key, uid.wrapping_add(1), 10), b'!');
        assert_eq!(change(key, uid, 10), b'+');
    }

    #[test]
    fn rejects_entire_malformed_or_out_of_scope_batch_before_setting_priority() {
        for args in [
            "",
            "-10",
            "-20 42:9",
            "-10 0:9",
            "-5 1:4",
            "0 9:2 -3:5",
            "5 9:2 4:6:8",
            "10 9:2 --help",
            "0 4294967295:42",
            "5 42:99999999999999999999",
        ] {
            assert!(
                request(args.split_whitespace().map(Into::into)).is_none(),
                "{args}"
            );
        }
        let (nice, keys) = request(["-10", "42:2", "33:5"].into_iter().map(Into::into)).unwrap();
        assert_eq!(nice, -10);
        assert_eq!(
            keys,
            [
                Key {
                    pid: 42,
                    start_ticks: 2
                },
                Key {
                    pid: 33,
                    start_ticks: 5
                }
            ]
        );
    }
}
