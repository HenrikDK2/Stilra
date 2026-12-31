//! Polkit helper for permanent deletion of verified paths. No shell commands.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

use std::{
    env,
    ffi::OsString,
    os::unix::ffi::OsStrExt,
    path::{Component, Path, PathBuf},
    process::ExitCode,
};

use stilra_os::permissions::{Seen, remove_verified_target};
use stilra_sys::peercred::effective_uid;

const MAX_TARGETS: usize = 4096;

fn main() -> ExitCode {
    if effective_uid() != 0 {
        eprintln!("Administrator rights required");
        return ExitCode::FAILURE;
    }

    let Some(_caller) = env::var("PKEXEC_UID")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&uid| uid != 0)
    else {
        eprintln!("Must be invoked through pkexec");
        return ExitCode::FAILURE;
    };

    let targets = match parse_args(env::args_os().skip(1)) {
        Ok(targets) => targets,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };

    for (path, seen) in targets {
        if let Err(error) = remove_verified_target(&path, seen) {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    }

    ExitCode::SUCCESS
}

fn parse_args(
    mut args: impl Iterator<Item = OsString>,
) -> Result<Vec<(PathBuf, Seen)>, &'static str> {
    let separator = args.next().ok_or("Missing argument separator")?;
    if separator != "--" {
        return Err("Expected '--' before targets");
    }

    let mut targets = Vec::new();
    while let Some(seen_arg) = args.next() {
        if targets.len() >= MAX_TARGETS {
            return Err("Too many targets");
        }

        let path_arg = args.next().ok_or("Incomplete target pair")?;
        let seen_text = seen_arg.to_str().ok_or("Invalid target identity")?;
        let seen = Seen::parse(seen_text).ok_or("Invalid target identity")?;
        let path = PathBuf::from(path_arg);
        if !is_valid_target_path(&path) {
            return Err("Invalid target path");
        }

        targets.push((path, seen));
    }

    if targets.is_empty() {
        return Err("No targets provided");
    }

    Ok(targets)
}

fn is_valid_target_path(path: &Path) -> bool {
    let has_dot_segment = path
        .as_os_str()
        .as_bytes()
        .split(|&byte| byte == b'/')
        .any(|segment| segment == b"." || segment == b"..");

    path.is_absolute()
        && !has_dot_segment
        && path.file_name().is_some()
        && path.parent().is_some()
        && !path.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::CurDir | Component::Prefix(_)
            )
        })
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStringExt;

    use super::*;

    fn os(text: &str) -> OsString {
        OsString::from(text)
    }

    #[test]
    fn parses_valid_pairs_including_colons_dashes_and_non_utf8_paths() {
        let seen = Seen::parse("100000:42:99").unwrap();
        let dir_seen = Seen::parse("40000:42:100").unwrap();
        let non_utf8 = OsString::from_vec(b"/tmp/bad\xffname:with:colons".to_vec());

        let parsed = parse_args(
            [
                os("--"),
                os(&seen.encode()),
                os("/home/user/-rf:colon file"),
                os(&dir_seen.encode()),
                non_utf8.clone(),
            ]
            .into_iter(),
        )
        .unwrap();

        assert_eq!(parsed.len(), 2);
        assert_eq!(
            parsed[0],
            (PathBuf::from("/home/user/-rf:colon file"), seen)
        );
        assert_eq!(parsed[1], (PathBuf::from(non_utf8), dir_seen));
    }

    #[test]
    fn rejects_missing_separator_empty_odd_bad_seen_and_invalid_paths() {
        let valid_seen = "100000:1:2";
        let cases: &[&[&str]] = &[
            &[],
            &["--"],
            &[valid_seen, "/tmp/file"],
            &["-x", valid_seen, "/tmp/file"],
            &["--", valid_seen],
            &["--", valid_seen, "/tmp/a", valid_seen],
            &["--", "not-a-seen", "/tmp/a"],
            &["--", "0:1:2", "/tmp/a"],
            &["--", "170000:1:2", "/tmp/a"],
            &["--", valid_seen, ""],
            &["--", valid_seen, "relative/path"],
            &["--", valid_seen, "/"],
            &["--", valid_seen, "/tmp/./a"],
            &["--", valid_seen, "/tmp/../etc/passwd"],
        ];

        for args in cases {
            assert!(parse_args(args.iter().map(|s| os(s))).is_err(), "{args:?}");
        }

        // Non-UTF-8 Seen argument must be rejected.
        let bad_seen = OsString::from_vec(b"100000:1:\xff".to_vec());
        assert!(parse_args([os("--"), bad_seen, os("/tmp/a")].into_iter()).is_err());
    }

    #[test]
    fn enforces_max_targets_cap() {
        let mut at_limit = Vec::with_capacity(1 + MAX_TARGETS * 2);
        at_limit.push(os("--"));
        for i in 0..MAX_TARGETS {
            at_limit.push(os("100000:1:2"));
            at_limit.push(os(&format!("/tmp/item-{i}")));
        }

        assert_eq!(
            parse_args(at_limit.clone().into_iter()).unwrap().len(),
            MAX_TARGETS
        );

        at_limit.push(os("100000:1:2"));
        at_limit.push(os("/tmp/item-overflow"));
        assert!(parse_args(at_limit.into_iter()).is_err());
    }
}
