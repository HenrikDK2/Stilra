//! What the lock, polkit and greeter cases share: private PAM/polkit helper fixtures, a
//! listener a helper reports to, and protocol-log cursor shapes.
//!
//! ```text
//! let helper = lockgreet::lock_helper(&journey.home());
//! let lock = journey.launch_env(env!("CARGO_BIN_EXE_stilra-lock"), &[], &lockgreet::lock_env(&helper));
//! journey.until("the lock to cover the output", |j| ..);
//! ```

use crate::{App, Frame, Journey, Pixels, Rect, frame};
use std::{
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver},
};
use stilra_wm_control::{Compositor, LockRecovery};

/// The PAM conversation the lock runs (`lock_policy.py` `write_helper`): one transaction of
/// both PAM operations for service `stilra-lock`. Grants password `journey`, or an empty
/// answer when `finger-match` exists beside it; `account-denied` fails account management.
const LOCK_HELPER: &str = "#!/bin/sh\n\
[ $# = 4 ] && [ \"$1\" = stilra-lock ] && [ \"$3 $4\" = 'authenticate acct_mgmt' ] || exit 2\n\
home=${0%/*}\n\
if IFS= read -r answer; then\n\
  [ \"$answer\" = journey ] && [ -z \"$(cat)\" ] || exit 1\n\
elif [ -n \"$answer\" ] || [ ! -e \"$home/finger-match\" ]; then\n\
  exit 1\n\
fi\n\
[ ! -e \"$home/account-denied\" ]\n";

/// A helper that never answers: it reads the password, opens the `pending-auth` FIFO beside
/// it for writing and blocks holding it (`sleep` inherits the descriptor), so the reader sees
/// end-of-file only once the helper is gone.
const PENDING_HELPER: &str = "#!/bin/sh\n\
cat > /dev/null\n\
exec 3> \"${0%/*}/pending-auth\"\n\
exec sleep 3600\n";

/// Writes `script` to `path`, mode 0700.
pub fn executable(path: &Path, script: &str) -> PathBuf {
    fs::write(path, script).expect("write a helper fixture");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("make it executable");

    path.to_owned()
}

/// Writes the lock's PAM helper into `home`.
pub fn lock_helper(home: &Path) -> PathBuf {
    executable(&home.join("check-journey-password"), LOCK_HELPER)
}

/// Environment of a lock client: its PAM helper, the account, the protocol log on stderr.
pub fn lock_env(helper: &Path) -> Vec<(&'static str, String)> {
    vec![
        ("LOCK_HELPER", helper.display().to_string()),
        ("LOCK_USER", "journey".into()),
        ("WAYLAND_DEBUG", "client".into()),
    ]
}

/// [`Journey::launch_env`] with owned values.
pub fn launch<C: Compositor>(
    journey: &mut Journey<C>,
    exe: &str,
    env: &[(&'static str, String)],
) -> usize {
    let env: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();

    journey.launch_env(exe, &[], &env)
}

/// Whether the 800 px wide monitor that starts at `left` shows the clock of the lock or login
/// screen: white, where the standard wallpaper and the login screen's gradient are dark.
pub fn clock(frame: &Frame, left: i32) -> bool {
    let bright = |rgb: [u8; 3]| rgb.iter().all(|&channel| channel > 200);
    frame
        .pixels([left + 330, 60, 140, 40])
        .any(|(_, _, rgb)| bright(rgb))
}

/// How often a lock client with this protocol log committed a frame for the monitor `name`.
pub fn commits(log: &str, name: &str) -> usize {
    let output = log.lines().find_map(|line| {
        let (event, _) = line.split_once(&format!(".name, (Some(\"{name}\"))"))?;
        event.rsplit_once(' ').map(|(_, output)| output)
    });
    let output = output.expect("the lock knows the monitor");
    let role = |line: &&str| line.contains(".get_lock_surface(") && line.contains(output);
    let role = log.lines().find(role).expect("it has a lock surface");
    let surface = role.split(", ").find(|word| word.starts_with("wl_surface"));
    let commit = format!("{}.commit()", surface.expect("a surface"));
    log.lines().filter(|line| line.ends_with(&commit)).count()
}

/// Prepare the replacement before terminating the original lock. Its child
/// and Wayland socket stay with the supervisor. Read its ordinary status lines.
pub fn prepare_recovery<C: Compositor>(
    journey: &mut Journey<C>,
    exe: &str,
) -> impl Fn(&str) -> bool + use<C> {
    let home = journey.home();
    let helper = lock_helper(&home);
    let log = home.join("recovery.log");
    journey.set_lock_recovery(LockRecovery {
        program: exe.into(),
        args: Vec::new(),
        env: lock_env(&helper)
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
        env_remove: vec!["WAYLAND_DEBUG".to_owned()],
        stdout: Some(log.clone()),
        stderr: Some(home.join("recovery.stderr")),
    });
    move |event| {
        fs::read_to_string(&log)
            .unwrap()
            .lines()
            .any(|line| line == event)
    }
}

/// Record the whole authentication conversation. Each key transition must
/// reach the lock client with an opaque ID matching its compositor dispatch.
pub fn record_keys<C: Compositor>(
    journey: &Journey<C>,
) -> impl FnOnce(&mut Journey<C>, usize) + use<C> {
    journey.start_profile();
    move |journey, events| {
        // The profiler uses a half-open interval. A successful unlock can
        // finish in the same virtual instant as the final keystroke.
        journey.advance(std::time::Duration::from_nanos(1));
        let samples = journey.stop_profile();
        let ids = |name| {
            samples
                .iter()
                .filter(|s| s.name == name)
                .map(|s| s.args[1])
                .collect::<Vec<_>>()
        };
        let dispatch = ids("key-dispatch");
        assert_eq!(dispatch.len(), events);
        assert!(dispatch.iter().all(|&id| id > u64::from(u32::MAX)));
        assert!(dispatch.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(ids("key-delivery-surface"), dispatch);
    }
}

/// A helper that holds authentication open until it is killed, and a reader of its FIFO.
pub struct Pending {
    pub helper: PathBuf,
    events: Receiver<std::io::Result<()>>,
    connected: bool,
}

fn observe(
    sender: &mpsc::Sender<std::io::Result<()>>,
    reader: std::io::Result<impl Read>,
) -> Result<(), mpsc::SendError<std::io::Result<()>>> {
    let mut reader = match reader {
        Ok(reader) => reader,
        Err(error) => return sender.send(Err(error)),
    };
    sender.send(Ok(()))?;
    sender.send(std::io::copy(&mut reader, &mut std::io::sink()).map(drop))
}

fn pending_event(events: &Receiver<std::io::Result<()>>) -> std::io::Result<bool> {
    match events.try_recv() {
        Ok(result) => result.map(|()| true),
        Err(mpsc::TryRecvError::Empty) => Ok(false),
        Err(mpsc::TryRecvError::Disconnected) => {
            Err(std::io::Error::other("pending-auth disconnected"))
        }
    }
}

impl Pending {
    pub fn new(home: &Path) -> Self {
        let fifo = home.join("pending-auth");
        let made = Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("run mkfifo");
        assert!(made.success(), "mkfifo pending-auth");
        let (sender, events) = mpsc::channel();

        // Opening blocks until the helper opens its end; reading ends at its last close.
        std::thread::spawn(move || {
            if let Err(error) = observe(&sender, fs::File::open(&fifo)) {
                eprintln!("pending-auth: {error}");
            }
        });

        Self {
            helper: executable(&home.join("wait-for-lock-owner"), PENDING_HELPER),
            events,
            connected: false,
        }
    }

    /// Whether the helper holds its end (authentication is in progress); never blocks.
    pub fn connected(&mut self) -> bool {
        if !self.connected {
            self.connected = pending_event(&self.events).expect("observe pending-auth");
        }

        self.connected
    }

    /// Whether the connected helper is gone (end-of-file); never blocks.
    pub fn ended(&mut self) -> bool {
        assert!(self.connected, "the helper connected first");

        pending_event(&self.events).expect("observe pending-auth")
    }
}

/// `wp_cursor_shape_device_v1` shapes: the arrow and the text cursor.
pub const SHAPE_DEFAULT: u32 = 1;
pub const SHAPE_TEXT: u32 = 9;

/// The shape a `WAYLAND_DEBUG` line sets, if it is a `set_shape` request.
fn shape(line: &str) -> Option<u32> {
    let call = line.split("wp_cursor_shape_device_v1@").nth(1)?;
    let arguments = call.trim_start_matches(|c: char| c.is_ascii_digit());
    let arguments = arguments.strip_prefix(".set_shape(")?;

    arguments
        .split(", ")
        .nth(1)?
        .trim_end_matches(')')
        .parse()
        .ok()
}

/// The cursor shapes in an app's `WAYLAND_DEBUG` log, in order.
pub fn cursor_shapes(app: &App) -> Vec<u32> {
    app.log().lines().filter_map(shape).collect()
}

/// The pointer cursor (a button under the pointer).
pub const SHAPE_POINTER: u32 = 4;

/// Reads an app's `set_shape` requests forward, like `greeter_cases.py` `cursor`: each
/// [`Shapes::next`] consumes requests up to and including the first one of `shape`.
#[derive(Default)]
pub struct Shapes {
    seen: usize,
}

impl Shapes {
    /// Whether `shape` was requested since the last match; never blocks.
    pub fn next(&mut self, app: &App, shape: u32) -> bool {
        let shapes = cursor_shapes(app);
        let found = shapes[self.seen.min(shapes.len())..]
            .iter()
            .position(|&set| set == shape);

        if let Some(offset) = found {
            self.seen += offset + 1;
        }

        found.is_some()
    }
}

/// Around the last left-button press in a `WAYLAND_DEBUG` log: the shapes set between it
/// and its release, and those set after the release; `None` before the release arrived.
pub fn shapes_around_release(log: &str) -> Option<(Vec<u32>, Vec<u32>)> {
    let lines: Vec<&str> = log.lines().collect();
    let button = |line: &str, state: &str| {
        line.contains("wl_pointer@") && line.contains(".button, ") && line.ends_with(state)
    };

    let press = lines.iter().rposition(|line| button(line, "272, 1)"))?;
    let release = press
        + lines[press..]
            .iter()
            .position(|line| button(line, "272, 0)"))?;
    let shapes = |range: &[&str]| range.iter().copied().filter_map(shape).collect();

    Some((shapes(&lines[press..release]), shapes(&lines[release..])))
}

/// Whether an app's surface got keyboard focus (`WAYLAND_DEBUG` `wl_keyboard.enter`):
/// typing before it is lost.
pub fn keyboard_entered(app: &App) -> bool {
    app.log()
        .lines()
        .any(|line| line.contains("<- wl_keyboard@") && line.contains(".enter, "))
}

/// A prompt drawn as one horizontally centred card holding the keyboard; returns the shown
/// frame and the card. `idle` is the frame before the prompt.
pub fn prompt_shown<C: Compositor>(
    journey: &mut Journey<C>,
    app: usize,
    idle: &Frame,
) -> (Frame, Rect) {
    journey.until("the prompt to take the keyboard", |journey| {
        keyboard_entered(journey.app(app))
    });
    let shown = journey.until_frame("the prompt to show", |frame| {
        frame::differs(frame, idle, WHOLE, 20)
    });
    let card = frame::changed(idle, &shown, 2).expect("the prompt drew");
    let middle = card[0] + card[2] / 2;
    assert!(
        (middle - 640).abs() <= 2 && card[2] < 1000,
        "the prompt is one centred card: {card:?}"
    );

    (shown, card)
}

/// Waits until the frame matches `idle` again (the prompt closed).
pub fn prompt_closed<C: Compositor>(journey: &mut Journey<C>, idle: &Frame) {
    journey.until_frame("the prompt to close", |frame| {
        !frame::differs(frame, idle, WHOLE, 2)
    });
}

/// The 1280x800 test output.
const WHOLE: Rect = [0, 0, 1280, 800];

/// Lines an app printed on stdout that equal `line` exactly (its log mixes stderr in).
pub fn printed(app: &App, line: &str) -> usize {
    app.log().lines().filter(|row| *row == line).count()
}

type Job<S> = Box<dyn FnOnce(&mut S) -> std::io::Result<u32> + Send>;

/// A blocking bus fake `S` on its own thread, so the test keeps serving the compositor
/// while the fake waits on the bus. Each job runs there in order and hands back a number
/// (typically a call serial); a failed job ends the thread and the waiting test panics.
pub struct Worker<S> {
    jobs: mpsc::Sender<Job<S>>,
    done: Receiver<u32>,
}

impl<S: Send + 'static> Worker<S> {
    pub fn start(mut state: S) -> Self {
        let (jobs, queue) = mpsc::channel::<Job<S>>();
        let (results, done) = mpsc::channel();

        std::thread::spawn(move || {
            for job in queue {
                let value = job(&mut state).expect("the fake's bus exchange");

                if results.send(value).is_err() {
                    break;
                }
            }
        });

        Self { jobs, done }
    }

    /// Run `job` on the fake's thread and wait, on the journey clock, for its result.
    pub fn run<C: Compositor>(
        &self,
        journey: &mut Journey<C>,
        what: &str,
        job: impl FnOnce(&mut S) -> std::io::Result<u32> + Send + 'static,
    ) -> u32 {
        self.jobs.send(Box::new(job)).expect("the fake runs");
        let mut value = None;
        journey.until(what, |_| match self.done.try_recv() {
            Ok(result) => {
                value = Some(result);
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => panic!("the fake failed: {what}"),
        });

        value.expect("answered")
    }
}

#[test]
fn failed_read_or_lost_channel_is_not_completion() {
    let (sender, events) = mpsc::channel();
    observe(&sender, Ok(fs::File::open("/").unwrap())).unwrap();
    assert!(pending_event(&events).unwrap());
    assert!(pending_event(&events).is_err());
    drop(sender);
    assert!(pending_event(&events).is_err());
    let (sender, events) = mpsc::channel();
    drop(events);
    assert!(observe(&sender, Ok(std::io::empty())).is_err());
}
