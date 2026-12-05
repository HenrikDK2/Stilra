//! Flow harness for `wm-portal`: a private dbus-daemon and state directory per
//! flow, fake D-Bus peers, a fake wm, a fake PipeWire daemon and the real
//! portal binary, all driven by one epoll loop. Timeouts only fail hung flows.
mod flow;
pub mod pipewire;
mod portal;
pub mod screencast;
mod values;
pub mod wm;
pub mod wm_capture;
pub mod wm_frames;
mod wm_requests;
mod wm_session;
pub mod wm_shortcuts;

pub use flow::{Flow, PeerId};
pub use portal::ChildId;
pub use values::*;

use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
};

pub const PORTAL_NAME: &str = "org.freedesktop.impl.portal.desktop.wm";
pub const OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
pub const FRONTEND_NAME: &str = "org.freedesktop.portal.Desktop";
pub const SCREENCAST: &str = "org.freedesktop.impl.portal.ScreenCast";
pub const SCREENSHOT: &str = "org.freedesktop.impl.portal.Screenshot";
pub const REQUEST: &str = "org.freedesktop.impl.portal.Request";
pub const SESSION: &str = "org.freedesktop.impl.portal.Session";
pub const ACCESS_DENIED: &str = "org.freedesktop.DBus.Error.AccessDenied";

/// Flows in one test binary run in parallel threads of one process.
static NEXT_SANDBOX: AtomicU32 = AtomicU32::new(0);

/// Private directory (bus socket, XDG state and runtime dirs) and the
/// dbus-daemon listening in it. Dropping kills the daemon, then removes the
/// directory.
pub struct Sandbox {
    daemon: Child,
    pub directory: PathBuf,
    pub address: String,
}

impl Sandbox {
    pub fn start() -> Self {
        let index = NEXT_SANDBOX.fetch_add(1, Ordering::Relaxed);
        let name = format!("wm-portal-flow-{}-{index}", std::process::id());
        let directory = std::env::temp_dir().join(name);

        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(directory.join("state")).unwrap();
        std::fs::create_dir_all(directory.join("runtime")).unwrap();

        let address = format!("unix:path={}", directory.join("bus").display());
        let config = std::env::var("DBUS_TEST_SESSION_CONFIG")
            .map(|path| format!("--config-file={path}"))
            .unwrap_or_else(|_| "--session".into());

        let mut daemon = Command::new("dbus-daemon")
            .args([
                &config,
                "--nofork",
                "--print-address=1",
                &format!("--address={address}"),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is in the devshell");

        // The daemon prints its address once it listens.
        let mut ready = String::new();

        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert!(ready.starts_with(&address), "dbus-daemon said {ready:?}");

        Self {
            daemon,
            directory,
            address,
        }
    }

    /// `$XDG_STATE_HOME` of every portal in this flow.
    pub fn state_home(&self) -> PathBuf {
        self.directory.join("state")
    }

    pub fn grants_path(&self) -> PathBuf {
        self.state_home().join("stilra/share-grants")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}
