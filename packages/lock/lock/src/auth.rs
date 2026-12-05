//! Password check through the system's setuid `unix_chkpwd` helper.
//!
//! The dependency policy bans libpam, and an unprivileged process cannot read
//! `/etc/shadow`, so the check runs the helper that PAM itself uses: it is
//! started with the user name as its argument, reads the password and a
//! terminating NUL from stdin, and exits 0 when the password matches. The
//! helper must be installed setuid root (NixOS: `security.wrappers`, Arch and
//! Debian ship it with PAM). `LOCK_HELPER` names another program, for tests.

use std::{
    io::Write,
    os::unix::net::UnixStream,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::Sender,
};

/// Where the helper lives on the common distributions.
const HELPER_PATHS: [&str; 5] = [
    "/run/wrappers/bin/unix_chkpwd",
    "/usr/bin/unix_chkpwd",
    "/usr/sbin/unix_chkpwd",
    "/sbin/unix_chkpwd",
    "/bin/unix_chkpwd",
];

/// What the helper said about one password.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Granted,
    Denied,
    /// The helper is missing or could not run.
    Unavailable(String),
}

/// The account to check and the helper to ask.
pub struct Auth {
    helper: Option<PathBuf>,
    user: String,
}

impl Auth {
    /// The current user and the first helper found; `LOCK_USER` and `LOCK_HELPER` override both.
    pub fn from_env() -> Self {
        let helper = std::env::var_os("LOCK_HELPER")
            .map(PathBuf::from)
            .or_else(|| {
                HELPER_PATHS
                    .iter()
                    .map(PathBuf::from)
                    .find(|path| path.exists())
            });

        Self {
            helper,
            user: user_name(),
        }
    }

    pub fn user(&self) -> &str {
        &self.user
    }

    /// Checks `password` on a worker thread: the helper delays failures on purpose.
    ///
    /// The verdict goes to `verdicts`, then one byte to `wake` so the event loop notices.
    pub fn check(&self, password: String, verdicts: Sender<Verdict>, mut wake: UnixStream) {
        let helper = self.helper.clone();
        let user = self.user.clone();

        std::thread::spawn(move || {
            let verdict = run_helper(helper, &user, password);
            let _ = verdicts.send(verdict);
            let _ = wake.write_all(&[1]);
        });
    }
}

fn run_helper(helper: Option<PathBuf>, user: &str, password: String) -> Verdict {
    let Some(helper) = helper else {
        return Verdict::Unavailable("unix_chkpwd not found".into());
    };

    let child = Command::new(&helper)
        .args([user, "nonull"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    let mut child = match child {
        Ok(child) => child,
        Err(error) => return Verdict::Unavailable(format!("{}: {error}", helper.display())),
    };

    if let Some(mut stdin) = child.stdin.take() {
        let mut message = password.into_bytes();
        message.push(0);
        let _ = stdin.write_all(&message);
        message.fill(0);
    }

    match child.wait() {
        Ok(status) if status.success() => Verdict::Granted,
        Ok(_) => Verdict::Denied,
        Err(error) => Verdict::Unavailable(error.to_string()),
    }
}

/// The login name: `LOCK_USER`, else `USER`, else `LOGNAME`.
fn user_name() -> String {
    ["LOCK_USER", "USER", "LOGNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default()
}
