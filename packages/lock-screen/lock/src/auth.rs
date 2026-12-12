//! Run authentication and account validation in one system PAM transaction.

use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

use stilra_app::text_field::Credential;
use stilra_ui::TextEdit;

const SERVICE: &str = "stilra-lock";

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
    /// Resolve the session user and packaged helper, with overrides in private fixtures.
    pub fn from_env() -> Self {
        let helper = stilra_sys::fixture_var!("LOCK_HELPER")
            .map(PathBuf::from)
            .or_else(|| {
                let configured = ["/etc/pam.d/stilra-lock", "/usr/lib/pam.d/stilra-lock"]
                    .iter()
                    .any(|path| std::path::Path::new(path).is_file());
                if !configured {
                    return None;
                }

                option_env!("STILRA_PAMTESTER")
                    .into_iter()
                    .chain(["/usr/bin/pamtester", "/run/current-system/sw/bin/pamtester"])
                    .map(PathBuf::from)
                    .find(|path| path.is_file())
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
    pub fn check(&self, password: TextEdit<Credential>, verdicts: stilra_app::Mailbox<Verdict>) {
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

fn run_helper(helper: Option<PathBuf>, user: &str, mut password: TextEdit<Credential>) -> Verdict {
    if user.is_empty() || password.value().contains(['\0', '\n', '\r']) {
        return Verdict::Denied;
    }

    let Some(helper) = helper else {
        return Verdict::Unavailable("PAM service or helper unavailable".into());
    };

    let mut command = Command::new(&helper);
    command
        .args([SERVICE, user, "authenticate", "acct_mgmt"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let mut child = match stilra_sys::inherit::spawn_bound(command) {
        Ok(child) => child,
        Err(error) => return Verdict::Unavailable(format!("{}: {error}", helper.display())),
    };

    let submitted = child.stdin.take().is_some_and(|mut stdin| {
        password.is_empty()
            || password
                .consume(|field| field.input().submit(&mut stdin))
                .is_ok()
    });

    match child.wait() {
        Ok(status) if submitted && status.success() => Verdict::Granted,
        Ok(_) => Verdict::Denied,
        Err(error) => Verdict::Unavailable(error.to_string()),
    }
}

/// Resolve the caller's UID through the system account database.
fn user_name() -> String {
    let fixture =
        stilra_sys::fixture_var!("LOCK_USER").or_else(|| stilra_sys::fixture_var!("USER"));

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

#[test]
fn dump_protection_precedes_input_and_covers_authentication() {
    use std::{env, process::Command};
    use stilra_sys::secret::dumps_disabled;

    // Dumpability applies to the whole process. Isolate this check from
    // other tests and make both display and authentication unavailable.
    if env::var("WAYLAND_DISPLAY").as_deref() != Ok("/dev/null") {
        let status = Command::new(env::current_exe().unwrap())
            .env_clear()
            .env("XDG_DATA_DIRS", "/dev/null")
            .env("WAYLAND_DISPLAY", "/dev/null")
            .arg("dump_protection_precedes_input_and_covers_authentication")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    assert!(crate::app::run().is_err());
    assert!(dumps_disabled().unwrap());
    std::thread::spawn(|| {
        let mut password = Credential::field(32);
        password.insert('x');
        assert!(dumps_disabled().unwrap());
        assert!(matches!(
            run_helper(None, "fixture", password),
            Verdict::Unavailable(_)
        ));
        assert!(dumps_disabled().unwrap());
    })
    .join()
    .unwrap();
}
