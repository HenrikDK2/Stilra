//! Bounded output collection with a watchdog for the owned process group.

use std::{
    io::{self, Read},
    os::unix::process::CommandExt,
    process::{Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use super::{KILL_GRACE, SIGKILL, STOP_TICK, kill, terminate, wait_exited};

/// Run a child in its own process group and return its status with up to `capture`
/// bytes of stdout. Stderr is discarded.
///
/// The group gets SIGTERM after `timeout` or once `stop` returns true, and SIGKILL one
/// second later. A killed child is `TimedOut` or `Interrupted`.
///
/// ```no_run
/// use std::{process::Command, time::Duration};
/// let (status, out) = stilra_sys::process_output::run_timeout(
///     Command::new("date"), Duration::from_secs(5), || false, 64)?;
/// assert!(status.success() && !out.is_empty());
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn run_timeout(
    mut command: Command,
    timeout: Duration,
    stop: impl Fn() -> bool + Sync,
    capture: usize,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    command
        .stdin(Stdio::null())
        .stdout(if capture == 0 {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stderr(Stdio::null())
        .process_group(0);
    crate::event::unblock_termination_in_child(&mut command);
    crate::file_limit::restore_in_child(&mut command);

    if stop() {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }

    let mut child = command.spawn()?;
    drop(command);
    let pid = child.id();
    let mut output = Vec::new();
    let (done, finished) = mpsc::channel::<()>();

    let killed = thread::scope(|scope| {
        let stop = &stop;
        let watchdog = scope.spawn(move || watch(pid as i32, timeout, stop, &finished));

        if let Some(mut stdout) = child.stdout.take() {
            let _ = (&mut stdout).take(capture as u64).read_to_end(&mut output);
            let _ = io::copy(&mut stdout, &mut io::sink());
        }

        let exited = wait_exited(pid, || false);
        drop(done);
        let killed = watchdog.join().ok().flatten();
        exited.map(|()| killed)
    })?;
    let status = child.wait()?;

    match killed {
        Some(kind) => Err(io::Error::from(kind)),
        None => Ok((status, output)),
    }
}

/// Returns why the group was killed, if it was. The channel disconnects when the child exits.
fn watch(
    group: i32,
    timeout: Duration,
    stop: &impl Fn() -> bool,
    finished: &mpsc::Receiver<()>,
) -> Option<io::ErrorKind> {
    let deadline = Instant::now() + timeout;

    let kind = loop {
        let now = Instant::now();

        if stop() {
            break io::ErrorKind::Interrupted;
        }

        if now >= deadline {
            break io::ErrorKind::TimedOut;
        }

        if matches!(
            finished.recv_timeout(STOP_TICK.min(deadline - now)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ) {
            return None;
        }
    };

    terminate(group);

    if matches!(
        finished.recv_timeout(KILL_GRACE),
        Err(mpsc::RecvTimeoutError::Timeout)
    ) {
        // SAFETY: the leader stays unreaped until the caller has joined this thread.
        unsafe { kill(-group, SIGKILL) };
    }

    Some(kind)
}
