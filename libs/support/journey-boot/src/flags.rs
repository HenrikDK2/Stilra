//! The bwrap command line of one case, each flag with the reason it exists.
//!
//! Ported from `tools/scripts/dev/sandbox`, minus what tier 2 does not need: no repository or cargo
//! registry mount (cases run built binaries, not cargo), no render node or `/sys` (lavapipe
//! only), no host Wayland or bus socket (each case brings its own).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// One bwrap argument group and why the case needs it.
pub struct Flag {
    pub args: Vec<OsString>,
    pub reason: &'static str,
}

/// Host paths the sandbox exposes.
pub struct Mounts {
    /// Built binaries (`.target/debug`), read-only at [`BIN`].
    pub binaries: PathBuf,
    /// The harness binary itself, run as the in-sandbox agent.
    pub agent: PathBuf,
    /// Per-case home, writable at [`HOME`].
    pub home: PathBuf,
    /// Per-case runtime directory (sockets), writable at the runtime path.
    pub runtime: PathBuf,
    /// Per-case log directory, writable at [`LOGS`].
    pub logs: PathBuf,
    /// Font directory of the dev shell (`JOURNEY_FONTS`).
    pub fonts: Option<PathBuf>,
    /// Nix store shell for `/bin/sh` and `env` for `/usr/bin/env`.
    pub shell: PathBuf,
    pub env: PathBuf,
}

pub const BIN: &str = "/stilra/bin";
pub const AGENT: &str = "/stilra/agent";
pub const HOME: &str = "/home/journey";
pub const LOGS: &str = "/journey/logs";

/// `/run/user/UID` of the sandbox user.
pub fn runtime_dir(uid: u32) -> String {
    format!("/run/user/{uid}")
}

fn flag(args: &[&dyn AsRef<std::ffi::OsStr>], reason: &'static str) -> Flag {
    Flag {
        args: args.iter().map(|arg| arg.as_ref().to_owned()).collect(),
        reason,
    }
}

/// Every flag before the command, in order.
pub fn flags(mounts: &Mounts, uid: u32) -> Vec<Flag> {
    let runtime = runtime_dir(uid);
    let mut flags = vec![
        flag(
            &[&"--unshare-all"],
            "new user (when unprivileged), mount, pid, net, ipc, uts and cgroup namespaces: a case \
             sees no host process, socket, network or abstract socket",
        ),
        flag(
            &[&"--die-with-parent"],
            "the sandbox dies with the harness; pid-namespace teardown then kills every process",
        ),
        flag(
            &[&"--new-session"],
            "a new terminal session: no TIOCSTI injection into the caller's terminal",
        ),
        flag(
            &[&"--cap-drop", &"ALL"],
            "no capabilities, also when the harness runs as root",
        ),
        flag(
            &[&"--clearenv"],
            "no host variable leaks; the case sets each one explicitly",
        ),
        flag(
            &[&"--ro-bind", &"/nix/store", &"/nix/store"],
            "toolchain, Mesa/lavapipe and libraries, read-only",
        ),
        flag(
            &[&"--ro-bind", &mounts.binaries, &BIN],
            "the binaries under test, read-only",
        ),
        flag(
            &[&"--ro-bind", &mounts.agent, &AGENT],
            "the in-sandbox agent, read-only",
        ),
        flag(
            &[&"--proc", &"/proc"],
            "a procfs of the new pid namespace only",
        ),
        flag(
            &[&"--dev", &"/dev"],
            "a minimal /dev (null, zero, random, tty, shm); no GPU or input",
        ),
        flag(
            &[&"--dev-bind-try", &"/dev/udmabuf", &"/dev/udmabuf"],
            "shm import as on the host, when present",
        ),
        flag(&[&"--tmpfs", &"/tmp"], "private /tmp"),
        flag(&[&"--tmpfs", &"/home"], "no host home"),
        flag(
            &[&"--bind", &mounts.home, &HOME],
            "the case's own home (config, state, data)",
        ),
        flag(&[&"--tmpfs", &"/run"], "no host runtime state"),
        flag(
            &[&"--bind", &mounts.runtime, &runtime],
            "the case's runtime dir: buses, Wayland socket",
        ),
        flag(
            &[&"--chmod", &"0700", &runtime],
            "runtime dir private as XDG requires",
        ),
        flag(
            &[&"--bind", &mounts.logs, &LOGS],
            "process logs, readable by the harness",
        ),
        flag(
            &[&"--ro-bind", &"/etc/passwd", &"/etc/passwd"],
            "user name and home lookup",
        ),
        flag(
            &[&"--ro-bind", &"/etc/group", &"/etc/group"],
            "group lookup",
        ),
        flag(
            &[&"--ro-bind", &mounts.shell, &"/bin/sh"],
            "a Nix-store shell: an FHS host /bin/sh cannot load without the host's libraries",
        ),
        flag(
            &[&"--ro-bind", &mounts.env, &"/usr/bin/env"],
            "same for env, used by shebangs",
        ),
        flag(&[&"--chdir", &HOME], "start in the case home"),
        flag(
            &[
                &"--ro-bind",
                &mounts.agent,
                &"/etc/stilra/headless-fixtures",
            ],
            "marks a headless test system (any file; as `tools/scripts/dev/sandbox`): fixture \
             overrides (`LOCK_HELPER`, `WM_TEST_*`) apply only where the case sets them",
        ),
    ];

    if let Some(fonts) = &mounts.fonts {
        flags.push(flag(
            &[&"--ro-bind", fonts, &"/usr/share/fonts"],
            "the pinned journey fonts, so text renders identically everywhere",
        ));
    }

    flags
}

/// The flags flattened into arguments.
pub fn arguments(flags: &[Flag]) -> Vec<OsString> {
    flags
        .iter()
        .flat_map(|flag| flag.args.iter().cloned())
        .collect()
}

/// Whether a host path is exposed by any flag (for tests and the review list).
pub fn exposes(flags: &[Flag], host: &Path) -> bool {
    flags
        .iter()
        .any(|flag| flag.args.iter().any(|arg| Path::new(arg) == host))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mounts() -> Mounts {
        Mounts {
            binaries: "/w/.target/debug".into(),
            agent: "/w/.target/debug/journey-boot".into(),
            home: "/c/home".into(),
            runtime: "/c/run".into(),
            logs: "/c/logs".into(),
            fonts: None,
            shell: "/nix/store/x-bash/bin/bash".into(),
            env: "/nix/store/x-coreutils/bin/env".into(),
        }
    }

    // Risk: a host home, runtime or GPU path reaching a case breaks isolation and lets a case
    // touch the live desktop.
    #[test]
    fn exposes_no_host_session_state() {
        let flags = flags(&mounts(), 1000);
        let args = arguments(&flags);

        for host in [
            "/root",
            "/home/user",
            "/run/user/1000/bus",
            "/dev/dri",
            "/sys",
            "/dev/kvm",
        ] {
            assert!(!exposes(&flags, Path::new(host)), "{host} exposed");
        }

        for required in [
            "--unshare-all",
            "--die-with-parent",
            "--clearenv",
            "--new-session",
        ] {
            assert!(args.iter().any(|arg| arg == required), "{required} missing");
        }

        assert!(flags.iter().all(|flag| !flag.reason.is_empty()));
    }
}
