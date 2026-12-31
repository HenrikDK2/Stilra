//! Process diagnostics. Call `init` before starting the application and keep
//! its guard until shutdown. Categories allow targeted verbosity.
//!
//! ```no_run
//! use stilra_log as log;
//! let _logs = log::init("wm");
//! let path = "/dev/input/event0";
//! log::warn!("input", device = path, "open failed");
//! ```

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(test, allow(clippy::unwrap_used, reason = "tests assert via unwrap"))]

mod app;
mod barrier;
mod emit;
mod error_chain;
pub mod flight;
mod repeat;
mod rotation;
mod sink;
mod stall;
#[cfg(test)]
mod tests;

pub use app::{capture_app_output, trim_app_output};
use barrier::crash;
pub use barrier::{fatal, flush};
#[doc(hidden)]
pub use emit::record;
pub use error_chain::ErrorChain;
pub use stall::StallGuard;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Nix builds compile a fixed-width placeholder that the package stamp replaces with the
/// revision, space padded, so a commit never recompiles Rust (nix/packages.nix).
const STAMPED_COMMIT: &str = env!("STILRA_BUILD_COMMIT");
const QUEUE_SIZE: usize = 256;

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
    dropped: Arc<AtomicUsize>,
    repeat_gate: Arc<repeat::RepeatGate>,
}

/// Revision this binary was built from.
fn commit() -> &'static str {
    STAMPED_COMMIT.trim()
}

static LOGGER: OnceLock<Logger> = OnceLock::new();
static TOTAL_DROPPED: AtomicUsize = AtomicUsize::new(0);

/// Total log records or flush barriers dropped by this process due to queue backpressure.
pub fn dropped_count() -> usize {
    TOTAL_DROPPED.load(Ordering::Relaxed)
}

pub(crate) fn record_drop(logger: &Logger) {
    logger.dropped.fetch_add(1, Ordering::Relaxed);
    TOTAL_DROPPED.fetch_add(1, Ordering::Relaxed);
}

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
    start(component, in_session(), Level::Info)
}

/// Start persistent diagnostics for a process that hosts a Stilra session.
///
/// ```no_run
/// let _logs = stilra_log::init_session("stilra-session");
/// ```
pub fn init_session(component: &'static str) -> Guard {
    start(component, true, Level::Info)
}

/// Log synchronously to stderr for a one-shot command.
///
/// ```no_run
/// let _logs = stilra_log::init_stderr("wm");
/// stilra_log::warn!("config", "invalid setting");
/// ```
pub fn init_stderr(component: &'static str) -> Guard {
    start(component, false, Level::Info)
}

/// Like [`init_stderr`], for a command whose stderr is read by people: no startup line, only
/// warnings and errors unless `STILRA_LOG` asks for more.
///
/// ```no_run
/// let _logs = stilra_log::init_warnings("profile");
/// ```
pub fn init_warnings(component: &'static str) -> Guard {
    start(component, false, Level::Warn)
}

fn start(component: &'static str, persistent: bool, level: Level) -> Guard {
    LOGGER.get_or_init(|| {
        assert!(
            !component.is_empty()
                && component
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        );
        let dropped = Arc::default();
        let repeat_gate = Arc::new(repeat::RepeatGate::new());
        let sender = persistent
            .then(|| start_writer(component, Arc::clone(&dropped), Arc::clone(&repeat_gate)))
            .flatten();

        let mut default = level;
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
            repeat_gate,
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
    dropped: Arc<AtomicUsize>,
    repeat_gate: Arc<repeat::RepeatGate>,
) -> Option<SyncSender<sink::Message>> {
    let (sender, receiver) = mpsc::sync_channel(QUEUE_SIZE);
    let sink = sink::Sink::new(component, directory(), dropped, repeat_gate);
    let worker = std::thread::Builder::new().name("stilra-log".into());
    let spawned =
        stilra_sys_mapping::event::spawn_signal_blocked(worker, move || sink.run(receiver));

    if let Err(error) = spawned {
        eprintln!("{component}: cannot start log writer: {error}");

        return None;
    }

    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        if std::thread::current().name() != Some("stilra-log")
            && !crash(format_args!("{panic}"), panic.location())
        {
            return;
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
