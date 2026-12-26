//! Process diagnostics. Call `init` before starting the application and keep
//! its guard until shutdown. Categories allow targeted verbosity.
//!
//! ```no_run
//! use stilra_log as log;
//! let _logs = log::init("wm");
//! let path = "/dev/input/event0";
//! log::warn!("input", device = path, "open failed");
//! ```

mod app;
mod rotation;
mod sink;

pub use app::{capture_app_output, trim_app_output};

use std::{
    backtrace::Backtrace,
    collections::HashMap,
    fmt::{self, Write},
    io::{self, Write as _},
    path::PathBuf,
    sync::{
        OnceLock,
        mpsc::{self, SyncSender},
    },
    time::{SystemTime, UNIX_EPOCH},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Nix builds compile a fixed-width placeholder that the package stamp replaces with the
/// revision, space padded, so a commit never recompiles Rust (nix/packages.nix).
const STAMPED_COMMIT: &str = env!("STILRA_BUILD_COMMIT");
const QUEUE_SIZE: usize = 256;
const MAX_LINE: usize = 8192;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
/// Severity used by the logging macros.
///
/// ```text
/// let severity = stilra_log::Level::Warn;
/// assert!(severity > stilra_log::Level::Info);
/// ```
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "debug" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

struct Logger {
    component: &'static str,
    default: Level,
    overrides: HashMap<String, Level>,
    sender: Option<SyncSender<sink::Message>>,
    dropped: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

/// Revision this binary was built from.
fn commit() -> &'static str {
    STAMPED_COMMIT.trim()
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

/// Environment entry inherited by processes started inside a Stilra session.
pub const SESSION_MARKER: (&str, &str) = ("STILRA_SESSION", "1");

/// Whether this process inherited the Stilra session marker.
///
/// ```
/// if stilra_log::in_session() {
///     // Register a session service.
/// }
/// ```
pub fn in_session() -> bool {
    std::env::var_os(SESSION_MARKER.0).is_some_and(|value| value == SESSION_MARKER.1)
}

/// Flushes queued records when the application returns from main.
///
/// ```no_run
/// let _logs = stilra_log::init("panel");
/// stilra_log::info!("startup", "ready");
/// ```
#[must_use]
pub struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        flush();
    }
}

/// Resolve the directory used for local diagnostics.
pub fn directory() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };

    absolute("STILRA_LOG_DIR").or_else(|| {
        absolute("XDG_STATE_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".local/state")))
            .map(|state| state.join("stilra/logs"))
    })
}

/// Start the process logger, with persistent diagnostics inside Stilra.
/// Use a static executable name made of ASCII letters, digits, hyphens or underscores.
pub fn init(component: &'static str) -> Guard {
    start(component, in_session())
}

/// Start persistent diagnostics for a process that hosts a Stilra session.
///
/// ```no_run
/// let _logs = stilra_log::init_session("stilra-session");
/// ```
pub fn init_session(component: &'static str) -> Guard {
    start(component, true)
}

/// Log synchronously to stderr for a one-shot command.
///
/// ```no_run
/// let _logs = stilra_log::init_stderr("wm");
/// stilra_log::warn!("config", "invalid setting");
/// ```
pub fn init_stderr(component: &'static str) -> Guard {
    start(component, false)
}

fn start(component: &'static str, persistent: bool) -> Guard {
    LOGGER.get_or_init(|| {
        assert!(
            !component.is_empty()
                && component
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        );
        let dropped = std::sync::Arc::default();
        let sender = persistent
            .then(|| start_writer(component, std::sync::Arc::clone(&dropped)))
            .flatten();

        let mut default = Level::Info;
        let mut overrides = HashMap::new();

        for rule in std::env::var("STILRA_LOG").unwrap_or_default().split(',') {
            if let Some((name, value)) = rule.trim().split_once('=') {
                if let Some(level) = Level::parse(value) {
                    overrides.insert(name.to_owned(), level);
                }
            } else if let Some(level) = Level::parse(rule.trim()) {
                default = level;
            }
        }

        Logger {
            component,
            default,
            overrides,
            sender,
            dropped,
        }
    });
    info!(
        "startup",
        version = VERSION,
        commit = commit(),
        args = std::env::args_os().skip(1).collect::<Vec<_>>(),
        "starting"
    );

    Guard
}

fn start_writer(
    component: &'static str,
    dropped: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> Option<SyncSender<sink::Message>> {
    let (sender, receiver) = mpsc::sync_channel(QUEUE_SIZE);
    let sink = sink::Sink::new(component, directory(), dropped);
    let worker = std::thread::Builder::new().name("stilra-log".into());
    let spawned =
        stilra_sys_mapping::event::spawn_signal_blocked(worker, move || sink.run(receiver));

    if let Err(error) = spawned {
        eprintln!("{component}: cannot start log writer: {error}");

        return None;
    }

    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        if std::thread::current().name() != Some("stilra-log") {
            crash(format_args!("{panic}"), panic.location());
        }

        previous(panic);
    }));

    Some(sender)
}

#[doc(hidden)]
pub fn enabled(level: Level, category: &str) -> bool {
    LOGGER.get().is_some_and(|logger| {
        level
            >= *logger
                .overrides
                .get(category)
                .or_else(|| logger.overrides.get(logger.component))
                .unwrap_or(&logger.default)
    })
}

/// Whether process diagnostics have been initialized.
pub fn initialized() -> bool {
    LOGGER.get().is_some()
}

struct Line(String);

impl fmt::Write for Line {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        for chunk in value.split_inclusive(['\n', '\r']) {
            let remaining = MAX_LINE - self.0.len();
            let end = chunk.floor_char_boundary(remaining.min(chunk.len()));
            let text = &chunk[..end];

            if let Some(body) = text.strip_suffix(['\n', '\r']) {
                self.0.push_str(body);

                if end < remaining {
                    self.0
                        .push_str(if text.ends_with('\n') { "\\n" } else { "\\r" });
                }
            } else {
                self.0.push_str(text);
            }

            if end < chunk.len() || self.0.len() == MAX_LINE {
                return Err(fmt::Error);
            }
        }

        Ok(())
    }
}

fn wall() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

#[doc(hidden)]
pub fn record(
    level: Level,
    category: &str,
    fields: fmt::Arguments<'_>,
    message: fmt::Arguments<'_>,
) {
    let Some(logger) = LOGGER.get() else {
        return;
    };

    let timestamp = wall();
    let mut line = Line(String::with_capacity(256));
    let _ = write!(
        line,
        "wall={}.{:09} mono_ns={} pid={} level={level:?} component={} \
         category={category}{fields} msg={message}",
        timestamp.as_secs(),
        timestamp.subsec_nanos(),
        stilra_sys_runtime::time::monotonic_ns(),
        std::process::id(),
        logger.component
    );
    line.0.push('\n');

    let Some(sender) = &logger.sender else {
        let _ = io::stderr().write_all(line.0.as_bytes());
        return;
    };

    match sender.try_send(sink::Message::Line(line.0, level >= Level::Warn)) {
        Ok(()) => {}
        Err(mpsc::TrySendError::Full(_)) => {
            logger
                .dropped
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        Err(mpsc::TrySendError::Disconnected(_)) => {}
    }
}

fn barrier(message: impl FnOnce(mpsc::Sender<()>) -> sink::Message) {
    if let Some(sender) = LOGGER.get().and_then(|logger| logger.sender.as_ref()) {
        let (done, wait) = mpsc::channel();

        if sender.send(message(done)).is_ok() {
            let _ = wait.recv();
        }
    }
}

/// Drain queued diagnostics before explicit exit or exec.
pub fn flush() {
    barrier(sink::Message::Flush);
}

/// Save a fatal diagnostic at its call site and flush before returning.
#[track_caller]
pub fn fatal(message: impl fmt::Display) {
    if !initialized() {
        eprintln!("{message}");
        return;
    }

    error!("fatal", "{message}");
    let at = std::panic::Location::caller();
    crash(format_args!("{message} at {at}"), Some(at));
}

/// `at` heads the report as `crash_at=file:line`, the one field reports may export.
fn crash(message: fmt::Arguments<'_>, at: Option<&std::panic::Location<'_>>) {
    barrier(|done| {
        let at = at.map_or_else(String::new, |at| {
            format!("crash_at={}:{}\n", at.file(), at.line())
        });
        let detail = format!(
            "{at}{message}\nversion={VERSION} commit={}\n{}",
            commit(),
            Backtrace::force_capture()
        );
        sink::Message::Crash(detail, wall().as_nanos(), done)
    });
}

#[doc(hidden)]
#[macro_export]
macro_rules! event {
    (
        $level:expr, $category:expr, $($field:ident = $value:expr,)*
        $message:literal $(, $arg:expr)* $(,)?
    ) => {
        if $crate::enabled($level, $category) {
            $crate::record(
                $level,
                $category,
                format_args!(concat!($(" ", stringify!($field), "={:?}",)* ""), $($value,)*),
                format_args!($message $(, $arg)*),
            );
        }
    };
}

// Each level forwards to event, e.g. warn!("input", "open failed") expands to
// event!(Level::Warn, "input", "open failed").
#[macro_export]
macro_rules! warn {
    ($($args:tt)+) => { $crate::event!($crate::Level::Warn, $($args)+) };
}

#[macro_export]
macro_rules! error {
    ($($args:tt)+) => { $crate::event!($crate::Level::Error, $($args)+) };
}

#[macro_export]
macro_rules! info {
    ($($args:tt)+) => { $crate::event!($crate::Level::Info, $($args)+) };
}

#[macro_export]
macro_rules! debug {
    ($($args:tt)+) => { $crate::event!($crate::Level::Debug, $($args)+) };
}
