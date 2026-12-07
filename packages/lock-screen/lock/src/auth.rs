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
    path::PathBuf,
    process::{Command, Stdio},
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
        let helper = stilra_os::fixture_var("LOCK_HELPER")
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
    /// The mailbox wakes the event loop when a verdict is ready.
    pub fn check(&self, password: String, verdicts: stilra_app::Mailbox<Verdict>) {
        let helper = self.helper.clone();
        let user = self.user.clone();

        std::thread::spawn(move || {
            let verdict = stilra_app::profiling::stage("service:lock-auth", [0; 3], || {
                run_helper(helper, &user, password)
            });
            let _ = verdicts.send(verdict);
        });
    }
}

fn run_helper(helper: Option<PathBuf>, user: &str, password: String) -> Verdict {
    if user.is_empty() || password.contains('\0') {
        return Verdict::Denied;
    }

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

/// Resolve the caller's UID through the system account database.
fn user_name() -> String {
    let fixture = stilra_os::fixture_var("LOCK_USER").or_else(|| stilra_os::fixture_var("USER"));

    if let Some(user) = fixture {
        return user.into_string().unwrap_or_default();
    }

    ["/usr/bin/id", "/run/current-system/sw/bin/id", "/bin/id"]
        .into_iter()
        .find_map(|path| {
            let output = Command::new(path).arg("-un").env_clear().output().ok()?;
            output
                .status
                .success()
                .then(|| String::from_utf8(output.stdout).ok())?
        })
        .map(|name| name.trim_end().to_owned())
        .unwrap_or_default()
}
