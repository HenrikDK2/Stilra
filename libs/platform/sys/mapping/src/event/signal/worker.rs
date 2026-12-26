use std::{
    io,
    thread::{Builder, JoinHandle},
};

use super::{
    EVENT_LOOP_SIGNALS, SIG_BLOCK, SIG_SETMASK, SIGRTMAX, SIGRTMIN, SignalSet, TERMINATION_SIGNALS,
    change_mask, child,
};

/// Spawn a worker that leaves process signals to the application event loop.
///
/// The worker inherits the blocked mask at creation. Synchronous faults still
/// reach the thread where they occur.
///
/// ```text
/// use stilra_sys_mapping::event::spawn_signal_blocked;
///
/// let worker = spawn_signal_blocked(std::thread::Builder::new(), || 42)?;
/// assert_eq!(worker.join().unwrap(), 42);
/// ```
pub fn spawn_signal_blocked<T: Send + 'static>(
    builder: Builder,
    run: impl FnOnce() -> T + Send + 'static,
) -> io::Result<JoinHandle<T>> {
    let mut blocked = SignalSet::default();
    blocked.clear();

    for signal in EVENT_LOOP_SIGNALS
        .into_iter()
        .chain(TERMINATION_SIGNALS)
        .chain(SIGRTMIN..=SIGRTMAX)
    {
        blocked.add(signal);
    }

    let mut previous = SignalSet::default();
    change_mask(SIG_BLOCK, &blocked, Some(&mut previous))?;
    child::remember(previous);
    let worker = builder.spawn(run);
    change_mask(SIG_SETMASK, &previous, None)?;

    worker
}
