//! Idle lock: the compositor itself starts the real `lock` once the session has been idle for
//! `idle.lock`, and the PAM-approved password unlocks it.
//!
//! Protects `docs/usage/session.md` (`idle { lock = ... }` runs the `lock` beside
//! the wm binary) and the lock's password flow; ported from the idle half of the Python `lock`
//! case (`shell_cases.py` "idle lock and unlock"). Tier 1 cannot prove it: the in-process
//! fixture has no listening socket, so the lock wm spawns can never connect.
//!
//! Event-driven: the autostarted Files window holds focus; the session lock unfocuses it
//! (`windows_changed`), the lock prints `drawn` once its first frame shows (followed in its
//! app log), and unlocking hands focus back. Pixels confirm the lock painted its prompt over
//! the screen centre (Files' empty list there, so the region does not change while Files
//! fills its rows) and that the centre is back unchanged after.

use crate::control::{Frame, Window};
use crate::host::Host;
use crate::session::{Desktop, Options};
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

/// The solid `wallpaper` block replaces the standard wallpaper: the centre check needs a uniform
/// backdrop (a picture made the centre region non-uniform).
/// Files autostarts so a listed window holds focus; idle lock after 60 s of (virtual) idle,
/// far beyond the real boot time, so only the clock skip below triggers it.
const CONFIG: &str = "app files {\n start = stilra-files\n}\n\
idle {\n dim = off\n lock = 60s\n screen-off = off\n}\noutput {\n scale = 1.2\n}\nwallpaper {\n mode = solid\n}\n";
/// Physical screen-centre region (1920x1080 output): Files' empty list, the lock's prompt.
const CENTRE: [usize; 4] = [700, 480, 520, 260];
const WAIT: Duration = Duration::from_secs(10);
const SKIP: Duration = Duration::from_secs(61);
/// The lock's PAM conversation fixture (as `stilra_journey::lockgreet`): grants `journey`.
const HELPER: &str = "#!/bin/sh\n\
[ $# = 4 ] && [ \"$1\" = stilra-lock ] && [ \"$3 $4\" = 'authenticate acct_mgmt' ] || exit 2\n\
IFS= read -r answer && [ \"$answer\" = journey ] && [ -z \"$(cat)\" ]\n";
/// evdev codes of `journey` and Enter.
const PASSWORD: [u32; 7] = [36, 24, 22, 19, 49, 18, 21];
const KEY_ENTER: u32 = 28;
/// Channel difference that only the lock's own drawing over the empty list reaches.
const HIDDEN: u8 = 120;
/// Largest channel difference allowed within the empty list and between before and after.
const SAME: u8 = 8;

/// Wall time of one run by phase.
#[derive(Debug, Default, Clone, Copy)]
pub struct Run {
    pub total: Duration,
    pub boot: Duration,
    pub lock: Duration,
    pub unlock: Duration,
}

fn files(windows: &[Window]) -> Option<&Window> {
    windows.iter().find(|window| window.app_id == "files")
}

/// The [`CENTRE`] pixels; scale 1.2 in `CONFIG` keeps the lock surface composed (no direct
/// scanout), so the capture shows it.
fn centre(frame: &Frame) -> io::Result<Vec<[u8; 3]>> {
    let [x, y, width, height] = CENTRE;

    if (frame.width as usize) < x + width || (frame.height as usize) < y + height {
        return Err(io::Error::other(format!(
            "frame {}x{} smaller than the centre region",
            frame.width, frame.height
        )));
    }

    let stride = frame.stride as usize;

    Ok((y..y + height)
        .flat_map(|row| (x..x + width).map(move |column| row * stride + column * 4))
        .map(|at| [frame.pixels[at], frame.pixels[at + 1], frame.pixels[at + 2]])
        .collect())
}

fn max_difference(left: &[[u8; 3]], right: &[[u8; 3]]) -> u8 {
    left.iter()
        .zip(right)
        .flat_map(|(one, other)| (0..3).map(move |channel| one[channel].abs_diff(other[channel])))
        .max()
        .unwrap_or(0)
}

/// Captures settled frames until `ready` accepts the [`CENTRE`] pixels; returns them.
///
/// Called once the awaited change already happened (focus event, `drawn`): passes only cover
/// the compositor composing it. Each is one round trip (settle query, then capture), no sleep.
fn until_frame(
    desktop: &mut Desktop,
    what: &str,
    mut ready: impl FnMut(&[[u8; 3]]) -> bool,
) -> io::Result<Vec<[u8; 3]>> {
    let deadline = Instant::now() + WAIT;

    loop {
        let settled = desktop.control().idle()?;
        let pixels = centre(&desktop.control().frame()?)?;

        if settled && ready(&pixels) {
            return Ok(pixels);
        }

        if Instant::now() > deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, what.to_owned()));
        }
    }
}

/// New lines of a file (`tail -F` from its end: inotify, no polling).
struct Follow {
    tail: Child,
    lines: Receiver<String>,
}

impl Follow {
    fn new(path: &Path) -> io::Result<Self> {
        // An existing file is followed by inotify; a missing one only by tail's 1 s poll.
        fs::create_dir_all(path.parent().expect("a log directory"))?;
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        let mut tail = Command::new("tail")
            .args(["-F", "-n", "0", "--"])
            .arg(path)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = tail.stdout.take().expect("piped above");
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });

        Ok(Self { tail, lines })
    }

    fn wait(&self, text: &str) -> io::Result<()> {
        let deadline = Instant::now() + WAIT;

        loop {
            let left = deadline.saturating_duration_since(Instant::now());

            match self.lines.recv_timeout(left) {
                Ok(line) if line == text => return Ok(()),
                Ok(_) => {}
                Err(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("the lock never printed {text:?}"),
                    ));
                }
            }
        }
    }
}

impl Drop for Follow {
    fn drop(&mut self) {
        let _ = self.tail.kill();
        let _ = self.tail.wait();
    }
}

fn focused_files(desktop: &mut Desktop, focused: bool) -> io::Result<Window> {
    let windows = desktop.control().wait_windows(WAIT, |windows| {
        files(windows).is_some_and(|window| window.focused == focused)
    })?;

    Ok(files(&windows).expect("matched above").clone())
}

fn steps(desktop: &mut Desktop, run: &mut Run) -> io::Result<()> {
    desktop.start_session()?;
    focused_files(desktop, true)?;
    let before = until_frame(
        desktop,
        "the screen centre never showed Files' empty list",
        |pixels| max_difference(pixels, &pixels[..1].repeat(pixels.len())) <= SAME,
    )?;
    run.boot = desktop.timings.session;

    // The session logs the lock's stdout; the lock prints `drawn` once its first frame shows.
    let lock_stdout = Follow::new(
        &desktop
            .dir
            .home
            .join("state/stilra/logs/apps/stilra-lock.log"),
    )?;
    let locking = Instant::now();
    desktop
        .control()
        .advance_clock(SKIP.as_nanos() as u64)
        .map_err(|error| io::Error::new(error.kind(), format!("idle skip: {error}")))?;
    focused_files(desktop, false).map_err(|error| {
        io::Error::new(error.kind(), format!("idle lock never took focus: {error}"))
    })?;
    lock_stdout.wait("drawn")?;
    // Its prompt covers the empty list: text and field differ far more than any compositing.
    until_frame(desktop, "the lock screen never covered Files", |region| {
        max_difference(&before, region) > HIDDEN
    })?;

    run.lock = locking.elapsed();
    let unlocking = Instant::now();

    for code in PASSWORD.into_iter().chain([KEY_ENTER]) {
        desktop.control().key(code, true)?;
        desktop.control().key(code, false)?;
    }

    focused_files(desktop, true).map_err(|error| {
        io::Error::new(error.kind(), format!("password did not unlock: {error}"))
    })?;
    let mut last = (0, 0);
    until_frame(desktop, "the centre differs after unlock", |region| {
        last = (
            max_difference(&before, region),
            before.iter().zip(region).filter(|(a, b)| a != b).count(),
        );
        last.0 <= SAME
    })
    .map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "{error}: max channel difference {}, {} pixels",
                last.0, last.1
            ),
        )
    })?;

    run.unlock = unlocking.elapsed();

    Ok(())
}

/// One idle-lock run in a fresh sandbox.
pub fn run(host: &Host, index: usize) -> io::Result<Run> {
    let started = Instant::now();
    let options = Options {
        name: format!("lock-idle-{index}"),
        config: CONFIG.into(),
        desktop_entries: vec!["packages/stilra-files/files/data/files.desktop".into()],
        env: vec![
            ("LOCK_HELPER", "/home/journey/check-journey-password".into()),
            ("LOCK_USER", "journey".into()),
        ],
    };

    let mut desktop = Desktop::prepare(host, &options)?;
    let helper = desktop.dir.home.join("check-journey-password");
    fs::write(&helper, HELPER)?;
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700))?;
    let mut run = Run::default();

    if let Err(error) = steps(&mut desktop, &mut run) {
        let logs = format!(
            "{error}\n--- wm.log\n{}\n--- lock.log\n{}",
            desktop.log_tail("wm.log", 2000),
            desktop.log_tail("lock.log", 1500),
        );
        let _ = desktop.teardown();
        return Err(io::Error::new(error.kind(), logs));
    }

    let leftovers = desktop.teardown()?.len();
    run.total = started.elapsed();

    if leftovers != 0 {
        return Err(io::Error::other(format!(
            "{leftovers} processes outlived the sandbox"
        )));
    }

    Ok(run)
}
