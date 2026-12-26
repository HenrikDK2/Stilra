//! Real Stilra apps as child processes on a socket pair (`WAYLAND_SOCKET`).
//!
//! Apps run out of process: each is a binary whose blocking event loop owns its
//! thread, and reads process-wide state (environment, config path, logging and
//! allocator statics). Children inherit the case environment, including the virtual
//! clock page, so their timers follow the same clock as the compositor.

use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
};

use stilra_wm_control::Compositor;

/// A running app; killed when dropped.
pub struct App {
    pub name: String,
    child: Child,
    /// The app's stdin, when launched with one (`Journey::launch_piped`).
    stdin: Option<ChildStdin>,
    /// Exited on purpose (`until_exit`, `kill`): later waits no longer treat it as a crash.
    pub(crate) retired: bool,
    log: PathBuf,
    pub(crate) listed_bytes: u64,
}

fn create_log(root: &Path, name: &str) -> std::io::Result<(PathBuf, File)> {
    for index in 0u64.. {
        let path = root.join(format!("{name}-{index}.log"));
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

impl App {
    pub(crate) fn spawn(
        fixture: &mut impl Compositor,
        root: &Path,
        exe: &str,
        args: &[&str],
        env: &[(&str, &str)],
        piped: bool,
    ) -> Self {
        let name = Path::new(exe).file_name().map_or_else(
            || exe.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        let socket = fixture.connect_external();
        let mut command = Command::new(exe);
        command
            .args(args)
            // Apps skip their own motion, as in the Python suite's sessions, unless the
            // case's `env` says otherwise. Not set for this process: the compositor's
            // motion follows the case's config.
            .env("WM_TEST_ANIMATIONS", "off")
            .envs(env.iter().copied())
            .current_dir(root.join("home"));
        let number = stilra_sys::inherit::descriptor(&mut command, &socket)
            .expect("pass the Wayland socket");
        let (log, output) = create_log(root, &name).expect("create the app log");
        command
            .env("WAYLAND_SOCKET", number.to_string())
            .stdin(if piped { Stdio::piped() } else { Stdio::null() })
            .stdout(output.try_clone().expect("duplicate the app log"))
            .stderr(output);
        let mut child = stilra_sys::inherit::spawn_bound(command)
            .unwrap_or_else(|error| panic!("start {exe}: {error}"));

        Self {
            name,
            stdin: child.stdin.take(),
            child,
            log,
            retired: false,
            listed_bytes: 0,
        }
    }

    /// The exit status once the app ended, without blocking.
    pub fn exited(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().expect("poll the app process")
    }

    /// Writes `line` and a newline to the app's stdin (`Journey::launch_piped`).
    pub fn send(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("app launched with a stdin pipe");
        writeln!(stdin, "{line}").expect("write to the app's stdin");
    }

    /// Everything the app wrote to stdout and stderr so far.
    pub fn log(&self) -> String {
        String::from_utf8_lossy(&self.log_bytes()).into_owned()
    }

    /// [`log`](Self::log) as raw bytes (output need not be UTF-8).
    pub(crate) fn log_reader(&self) -> File {
        File::open(&self.log).expect("open app log")
    }

    pub fn log_bytes(&self) -> Vec<u8> {
        std::fs::read(&self.log).expect("read app log")
    }

    /// Kills the app (SIGKILL, no cleanup) and reaps it; later waits no longer fail on it.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.retired = true;
    }

    /// Sends SIGTERM, as a session teardown does; wait with `Journey::until_exit`.
    pub fn terminate(&self) {
        self.signal("-TERM");
    }

    /// Stops the app where it is, so it answers nothing until [`Self::go_on`].
    pub fn pause(&self) {
        self.signal("-STOP");
    }

    /// Lets a paused app run again.
    pub fn go_on(&self) {
        self.signal("-CONT");
    }

    fn signal(&self, signal: &str) {
        let sent = Command::new("kill")
            .args([signal, &self.child.id().to_string()])
            .status()
            .expect("run kill");
        assert!(sent.success(), "signal {}", self.name);
    }

    /// CPU time the app has used so far, in clock ticks (user + system, from
    /// `/proc`); 0 once it is gone. A wait uses it to tell a starved app from an
    /// idle one.
    pub fn cpu_ticks(&self) -> u64 {
        let stat = match std::fs::read_to_string(format!("/proc/{}/stat", self.child.id())) {
            Ok(stat) => stat,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return 0,
            Err(error) => panic!("read app CPU ticks: {error}"),
        };
        let (_, rest) = stat.rsplit_once(')').expect("app command in stat");
        let mut ticks = rest.split_whitespace().skip(11);
        let mut next = || {
            ticks
                .next()
                .expect("app CPU field")
                .parse::<u64>()
                .expect("app CPU ticks")
        };
        next() + next()
    }

    /// Whether the app and the processes it started are still working
    /// ([`Activity`](crate::activity::Activity)); idle once it is gone.
    pub fn activity(&self) -> crate::activity::Activity {
        crate::activity::Activity::of(self.child.id())
    }

    /// A failure message naming the app, its status and its output.
    pub(crate) fn report(&mut self) -> String {
        let status = self
            .exited()
            .map_or_else(|| "running".into(), |status| status.to_string());
        let log = self.log();
        let start = (log.len().saturating_sub(4000)..log.len())
            .find(|&at| log.is_char_boundary(at))
            .unwrap_or(log.len());
        let tail = &log[start..];

        format!("{} ({status}) output:\n{tail}", self.name)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn two_instances_keep_independent_logs() {
    let root = stilra_test::Sandbox::new("app-logs");
    let (a, mut first) = create_log(root.path(), "app").unwrap();
    first.write_all(b"first").unwrap();
    let (b, mut second) = create_log(root.path(), "app").unwrap();
    second.write_all(b"second").unwrap();
    assert_eq!(std::fs::read(a).unwrap(), b"first");
    assert_eq!(std::fs::read(b).unwrap(), b"second");
}
