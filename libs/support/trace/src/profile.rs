//! Bounded process profiling on the same monotonic clock as legacy traces.

mod chrome;
mod control;
mod recorder;

pub use chrome::json_string;
pub use control::{Endpoint, forward_components};
pub use recorder::{
    Snapshot, enabled, register_control_thread, snapshot, snapshot_since, start, stop,
};

/// One timed observation. Instant events carry up to four numeric arguments.
///
/// ```
/// let recording = stilra_trace::profile::stop();
/// for sample in recording.samples() {
///     println!("{} {}", sample.timestamp_ns, sample.name);
/// }
/// ```
#[derive(Clone, Copy)]
pub struct Sample {
    pub name: &'static str,
    pub timestamp_ns: u64,
    pub duration_ns: Option<u64>,
    pub args: [u64; 4],
    pub thread: usize,
    pub counter: bool,
}

/// A scoped measurement produced by [crate::span!].
///
/// ```
/// let _paint = stilra_trace::span!("paint");
/// ```
pub struct Span {
    name: &'static str,
    epoch: usize,
    timestamp_ns: u64,
    args: [u64; 4],
}

impl Span {
    /// Monotonic time at which this span began.
    pub fn timestamp_ns(&self) -> u64 {
        self.timestamp_ns
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let duration = stilra_sys::time::monotonic_ns().saturating_sub(self.timestamp_ns);
        recorder::push(
            self.epoch,
            self.name,
            self.timestamp_ns,
            Some(duration),
            self.args,
            false,
        );
    }
}

#[doc(hidden)]
#[inline]
pub fn span(name: &'static str, args: impl FnOnce() -> [u64; 4]) -> Option<Span> {
    let epoch = recorder::epoch();
    (epoch != 0).then(|| Span {
        name,
        epoch,
        timestamp_ns: stilra_sys::time::monotonic_ns(),
        args: args(),
    })
}

#[doc(hidden)]
#[inline]
pub fn mark(counter: bool, event: impl FnOnce() -> (&'static str, [u64; 4])) {
    observe(counter, || Some(event()));
}

/// Record an existing trace event if it has a structured profile representation.
#[inline]
pub fn observe(counter: bool, event: impl FnOnce() -> Option<(&'static str, [u64; 4])>) {
    let epoch = recorder::epoch();

    if epoch != 0
        && let Some((name, args)) = event()
    {
        recorder::push(
            epoch,
            name,
            stilra_sys::time::monotonic_ns(),
            None,
            args,
            counter,
        );
    }
}

/// Record an interval timed on the monotonic clock by another subsystem.
#[inline]
pub fn interval(name: &'static str, start_ns: u64, duration_ns: u64, args: [u64; 4]) {
    let epoch = recorder::epoch();

    if epoch != 0 {
        recorder::push(epoch, name, start_ns, Some(duration_ns), args, false);
    }
}

/// Record the time until the returned guard is dropped.
#[macro_export]
macro_rules! span {
    ($name:expr) => {
        $crate::span!($name, [0; 4])
    };
    ($name:expr, $args:expr) => {
        $crate::profile::span($name, || $args)
    };
}

/// Record an instant with optional numeric arguments.
#[macro_export]
macro_rules! instant {
    ($name:expr) => {
        $crate::instant!($name, [0; 4])
    };
    ($name:expr, $args:expr) => {
        $crate::profile::mark(false, || ($name, $args))
    };
}

/// Record a counter value at the current time.
#[macro_export]
macro_rules! counter {
    ($name:expr, $value:expr) => {
        $crate::profile::mark(true, || ($name, [$value, 0, 0, 0]))
    };
}

pub use crate::{counter, instant, span};
