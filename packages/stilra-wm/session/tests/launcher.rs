//! `stilra-session` against a stand-in compositor and stand-in session tools.
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
};

/// The launcher, copied beside the programs it runs; each writes its steps to `log`.
struct Session {
    root: PathBuf,
}

impl Session {
    fn new(name: &str, compositor: &str) -> Self {
        // Private to the test sandbox: two runs of one build can be under way at once.
        let root = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("runtime")).unwrap();
        let session = Self { root };
        fs::copy(
            env!("CARGO_BIN_EXE_stilra-session"),
            session.root.join("stilra-session"),
        )
        .unwrap();
        session.script("stilra-wm", compositor);
        session.script(
            "dbus-update-activation-environment",
            "case \"$*\" in *=*) ;; *) sleep 0.3; echo \"imported DISPLAY=$DISPLAY\" >> \"$LOG\";; esac",
        );
        session.script("systemctl", "echo \"systemctl $2 $3\" >> \"$LOG\"");
        session
    }

    fn script(&self, name: &str, text: &str) {
        let path = self.root.join(name);
        fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Runs the session to its end; returns the steps in order.
    fn run(&self) -> Vec<String> {
        let log = self.root.join("log");
        let path = std::env::var("PATH").unwrap();
        let output = Command::new(self.root.join("stilra-session"))
            .env("PATH", format!("{}:{path}", self.root.display()))
            .env("LOG", &log)
            .env("HOME", &self.root)
            .env("XDG_STATE_HOME", self.root.join("state"))
            .env("XDG_RUNTIME_DIR", self.root.join("runtime"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let log = fs::read_to_string(log).unwrap();
        log.lines().map(str::to_owned).collect()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_compositor_hears_when_the_environment_is_imported() {
    let session = Session::new(
        "launcher-import",
        "printf ':7\\0/run/auth\\n' >&0\nread -r answer\necho \"answered $?\" >> \"$LOG\"",
    );
    let steps = session.run();
    let position = |step: &str| {
        steps
            .iter()
            .position(|line| line == step)
            .unwrap_or_else(|| panic!("no {step:?} in {steps:?}"))
    };

    assert!(position("imported DISPLAY=:7") < position("answered 0"));
    position("systemctl start stilra-session.target");
}

#[test]
fn a_compositor_that_ends_before_it_is_ready_ends_the_session() {
    let steps = Session::new("launcher-ended", "exec 0<&-\nsleep 0.2").run();

    assert!(
        !steps.iter().any(|step| step.contains("start")),
        "{steps:?}"
    );
}
