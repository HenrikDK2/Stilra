//! Whole-output screencopy while the lock screen is mapped (port of lock_flow.py's client and
//! the `--locked` table).

use super::client::{SIZES, WARMUP, capture_client, delivered, events, exit_status, micros};
use super::summary::{locked_line, stats};
use crate::client::Pipes;
use crate::common::Result;
use crate::common::rx::re;
use crate::fixture_io::{Scratch, wait_match};
use crate::session::Session;
use crate::umbrella::flow::{Deadline, send_keys};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

// Simulates the result of a PAM authentication and account check.
const FAKE_HELPER: &str = "#!/bin/sh
[ \"$*\" = \"stilra-lock tester authenticate acct_mgmt\" ] || exit 1
read -r password
[ \"$password\" = secret ]
";

const LOCK_PIPES: Pipes = Pipes {
    stdin: false,
    stdout: true,
    stderr: true,
};

/// Environment of a lock client: fake PAM helper, user, no wallpaper, `lock` on the path.
pub fn lock_env(directory: &Path, bin: &Path) -> Result<Vec<(String, String)>> {
    let helper = directory.join("chkpwd");
    fs::write(&helper, FAKE_HELPER).map_err(|e| e.to_string())?;
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    let path = std::env::var("PATH").unwrap_or_default();

    Ok(vec![
        ("LOCK_HELPER".into(), helper.display().to_string()),
        ("LOCK_USER".into(), "tester".into()),
        (
            "LOCK_WALLPAPER".into(),
            directory.join("none").display().to_string(),
        ),
        ("PATH".into(), format!("{}:{path}", bin.display())),
    ])
}

/// The `--locked` table: copy cost of a screencopy while the lock screen is mapped.
pub fn locked_table(bin: &Path, frames: usize) -> Result<()> {
    for size in SIZES {
        let _deadline = Deadline::arm(120, "capture benchmark");
        let scratch = Scratch::new("wm-flow-").map_err(|e| e.to_string())?;
        let owned = lock_env(scratch.path(), bin)?;
        let env: Vec<(&str, &str)> = owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let mut session = Session::start(bin, &["--size", size], &env, None)?;
        let mut lock = session.spawn(&bin.join("lock"), &[] as &[&str], &[], LOCK_PIPES)?;
        let stdout = lock.stdout.as_mut().ok_or("lock stdout")?;
        wait_match(stdout, re("^locked$"))?;
        wait_match(stdout, re("^drawn$"))?;
        let mut client = capture_client(&mut session, "wlr-sealed", "output", 0)?;

        for _ in 0..frames + WARMUP {
            client.send("c\n")?;
            delivered(&mut client)?;
        }

        send_keys(&mut session, &["s", "e", "c", "r", "e", "t", "Return"])?;

        if exit_status(&lock)? != 0 {
            return Err("lock client did not exit cleanly".into());
        }

        let trace = session.finish()?;
        let copies: Vec<f64> = events(&trace, "capture-frame")
            .map(|row| micros(row, 5, "copy-ns="))
            .collect::<Result<_>>()?;
        let row = stats(copies.get(WARMUP..).unwrap_or_default())?;
        println!("{}", locked_line(size, &row));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_env_writes_an_executable_helper_and_prefixes_the_path() {
        let scratch = Scratch::new("lock-env-test-").unwrap();
        let env = lock_env(scratch.path(), Path::new("/release")).unwrap();
        let mode = fs::metadata(scratch.path().join("chkpwd"))
            .unwrap()
            .permissions()
            .mode();

        assert_eq!(mode & 0o111, 0o111);
        assert!(
            env.iter()
                .any(|(k, v)| k == "PATH" && v.starts_with("/release:"))
        );
        assert!(env.contains(&("LOCK_USER".to_owned(), "tester".to_owned())));
    }
}
