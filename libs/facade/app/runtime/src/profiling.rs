//! Timed component work and owner counters for the profile collector.

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

pub use stilra_trace::profile::memory;

static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static PROFILE_TID: u64 = stilra_sys::scheduling::thread_id();
}

/// Keep the recorder tail when a component returns to its command entry point.
///
/// ```text
/// let status = stilra_app_runtime::profiling::on_exit("files", || 0);
/// assert_eq!(status, 0);
/// ```
pub fn on_exit<R>(component: &'static str, run: impl FnOnce() -> R) -> R {
    start_heap_sampler();
    let _exit_profile = stilra_trace::profile::flush_on_exit(component);

    run()
}

/// Enable tracing for a one-shot command with no profile control endpoint.
///
/// ```
/// stilra_app_runtime::profiling::start_one_shot();
/// ```
pub fn start_one_shot() {
    start_heap_sampler();

    if std::env::var("STILRA_PROFILE").as_deref() == Ok("1") {
        stilra_trace::profile::start();
    }
}

/// Start the heap sampler when the session is profiled (`STILRA_PROFILE=1` or an explicit
/// `STILRA_HEAP_SAMPLE_KIB`); a forwarded `start` command also starts it. Ordinary sessions
/// keep it off. Call early: allocations made before it starts are never sampled.
///
/// ```
/// if std::env::var_os("STILRA_PROFILE").is_none()
///     && std::env::var_os("STILRA_HEAP_SAMPLE_KIB").is_none()
/// {
///     stilra_app_runtime::profiling::start_heap_sampler();
///     assert!(!stilra_sys_profiling::heap_profile::enabled());
/// }
/// ```
pub fn start_heap_sampler() {
    stilra_trace::profile::start_heap_sampler();
}

pub(crate) fn endpoint() -> Option<stilra_trace::profile::Endpoint> {
    start_heap_sampler();
    stilra_trace::profile::Endpoint::component()
        .inspect_err(|error| crate::log("profile endpoint", error))
        .ok()
        .flatten()
}

pub(crate) fn attach<'a, M: 'static>(
    runtime: &mut crate::Runtime<'a, M>,
    endpoint: Option<stilra_trace::profile::Endpoint>,
    mut sample: impl FnMut(&M) + 'a,
) -> Result<(), std::io::Error> {
    if let Some(endpoint) = endpoint {
        runtime.on_readable(endpoint, move |model, control| {
            control.dispatch_component_with(|| sample(model))?;
            Ok(true)
        })?;
    }

    Ok(())
}

/// A process-scoped request key carried between submission and a worker.
///
/// ```text
/// let request = stilra_app_runtime::profiling::Request::new();
/// request.mark("service:queued", 0);
/// let result = request.measure("service:run", || 42);
/// assert_eq!(result, 42);
/// ```
#[derive(Clone, Copy, Default)]
pub struct Request(Option<NonZeroU64>);

impl Request {
    /// Mint a key only when recording is active.
    #[inline]
    pub fn new() -> Self {
        if stilra_trace::profile::enabled() {
            Self(NonZeroU64::new(
                NEXT_REQUEST.fetch_add(1, Ordering::Relaxed),
            ))
        } else {
            Self(None)
        }
    }

    #[inline]
    pub fn mark(self, kind: &'static str, subject: u64) {
        if let Some(id) = self.0 {
            milestone(kind, [id.get(), subject, 0]);
        }
    }

    #[inline]
    pub fn measure<R>(self, kind: &'static str, work: impl FnOnce() -> R) -> R {
        match self.0 {
            Some(id) => stage(kind, [id.get(), 0, 0], work),
            None => work(),
        }
    }
}

/// Register collector commands in an existing non-Wayland event loop.
///
/// ```no_run
/// let poll = stilra_sys::event::Poll::new()?;
/// let endpoint = stilra_app_runtime::profiling::watch(&poll, 1)?;
/// // On readiness, call endpoint.as_ref().unwrap().dispatch_component().
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn watch(
    poll: &stilra_sys::event::Poll,
    token: u64,
) -> std::io::Result<Option<stilra_trace::profile::Endpoint>> {
    use std::os::fd::AsFd;

    let endpoint = endpoint();

    if let Some(endpoint) = &endpoint {
        poll.watch(endpoint.as_fd(), token)?;
    }

    Ok(endpoint)
}

/// Time one stage with numeric correlation keys and no payload data.
///
/// ```text
/// let bytes = stilra_app_runtime::profiling::stage("service:read", [1, 0, 0], || vec![1u8]);
/// assert_eq!(bytes, [1]);
/// ```
#[inline]
pub fn stage<R>(
    kind: &'static str,
    [request, subject, sequence]: [u64; 3],
    work: impl FnOnce() -> R,
) -> R {
    let _span = stilra_trace::profile::span(kind, || {
        [request, subject, sequence, PROFILE_TID.with(|tid| *tid)]
    });
    work()
}

pub use stilra_trace::profile::{phase, phase_once};

/// Mark a completed step with keys from its existing request.
///
/// ```
/// stilra_app_runtime::profiling::milestone("service:ready", [1, 0, 0]);
/// ```
#[inline]
pub fn milestone(kind: &'static str, [request, subject, sequence]: [u64; 3]) {
    stilra_trace::profile::mark(false, || (kind, [request, subject, sequence, 0]));
}

/// Mark a step using existing numeric keys and return whether recording was active.
///
/// ```
/// stilra_app_runtime::profiling::wire_milestone("service:buffer-ready", || [1, 2, 3, 4]);
/// ```
#[inline]
pub fn wire_milestone(kind: &'static str, keys: impl FnOnce() -> [u64; 4]) -> bool {
    let mut recorded = false;
    stilra_trace::profile::mark(false, || {
        recorded = true;
        (kind, keys())
    });

    recorded
}

/// Sample the font and glyph caches owned by toolkit text.
#[cfg(feature = "ui")]
pub fn text(text: &stilra_ui_core_paint::Text) {
    memory("memory:Glyph cache", text.glyph_bytes(), 0, (0, 0));
    memory("memory:Font cache", text.font_bytes(), 0, (0, 0));
}

/// Mark the first two buffers handed to the compositor, once per process.
pub fn first_commit() {
    static SEEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

    if let Some(name) = commit_phase(&SEEN) {
        phase(name);
    }
}

#[test]
fn startup_counter_stops_after_second_commit() {
    use std::sync::atomic::{AtomicU8, Ordering};
    let count = AtomicU8::new(0);
    assert_eq!(commit_phase(&count), Some("startup:first-commit"));
    assert_eq!(commit_phase(&count), Some("startup:second-commit"));
    assert_eq!(commit_phase(&count), None);
    assert_eq!(count.load(Ordering::Relaxed), 2);
    count.store(u8::MAX, Ordering::Relaxed);
    assert_eq!(commit_phase(&count), None);
    assert_eq!(count.load(Ordering::Relaxed), u8::MAX);
}

fn commit_phase(count: &std::sync::atomic::AtomicU8) -> Option<&'static str> {
    use std::sync::atomic::Ordering::Relaxed;
    match count.try_update(Relaxed, Relaxed, |seen| (seen < 2).then(|| seen + 1)) {
        Ok(0) => Some("startup:first-commit"),
        Ok(1) => Some("startup:second-commit"),
        _ => None,
    }
}
