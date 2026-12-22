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
/// let (status, out) = stilra_sys_proc::process_output::run_timeout(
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
    command.stdin(Stdio::null());
    run_timeout_stdin(command, timeout, stop, capture)
}

/// Like [`run_timeout`], keeping the caller's configured stdin.
pub fn run_timeout_stdin(
    mut command: Command,
    timeout: Duration,
    stop: impl Fn() -> bool + Sync,
    capture: usize,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    command
        .stdout(if capture == 0 {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stderr(Stdio::null());
    let (status, out, _) = guarded(command, Limit::Graceful(timeout), stop, |stdout| {
        Ok(prefix(stdout, capture))
    })?;
    Ok((status, out))
}

/// Stream stdout from a command with prepared stdin until an absolute deadline.
/// Drain stderr concurrently, retaining its first 4096 bytes for diagnostics.
/// A rejected stream or expired deadline immediately kills the owned process
/// group. The consumer must only block on reading the supplied stream.
///
/// ```no_run
/// use std::{io::Read, process::{Command, Stdio}, time::{Duration, Instant}};
/// let mut cmd = Command::new("date");
/// cmd.stdin(Stdio::null());
/// let (status, text, _) = stilra_sys_proc::process_output::read_until(
///     cmd, Instant::now() + Duration::from_secs(5), |out| {
///         let mut text = String::new();
///         out.take(64).read_to_string(&mut text)?;
///         Ok(text)
///     })?;
/// assert!(status.success());
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn read_until<T>(
    mut command: Command,
    deadline: Instant,
    consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
) -> io::Result<(ExitStatus, T, Vec<u8>)> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    guarded(command, Limit::Strict(deadline), || false, consume)
}

#[derive(Clone, Copy)]
enum Limit {
    Graceful(Duration),
    Strict(Instant),
}

fn prefix(mut stream: impl Read, cap: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = (&mut stream).take(cap as u64).read_to_end(&mut bytes);
    let _ = io::copy(&mut stream, &mut io::sink());
    bytes
}

fn guarded<T>(
    mut command: Command,
    limit: Limit,
    stop: impl Fn() -> bool + Sync,
    consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
) -> io::Result<(ExitStatus, T, Vec<u8>)> {
    command.process_group(0);
    stilra_sys::event::restore_signals_in_child(&mut command);
    stilra_sys::event::unblock_termination_in_child(&mut command);
    stilra_sys::file_limit::restore_in_child(&mut command);
    if stop() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if matches!(limit, Limit::Strict(until) if Instant::now() >= until) {
        return Err(io::ErrorKind::TimedOut.into());
    }

    let mut child = command.spawn()?;
    drop(command);
    let pid = child.id();
    let (done, finished) = mpsc::channel::<()>();
    let (value, diagnostics, exited, killed) = thread::scope(|scope| {
        let stop = &stop;
        let watchdog = scope.spawn(move || watch(pid as i32, limit, stop, &finished));
        let stderr = child
            .stderr
            .take()
            .map(|err| scope.spawn(move || prefix(err, 4096)));
        let value = match child.stdout.take() {
            Some(mut stdout) => consume(&mut stdout),
            None => consume(&mut io::empty()),
        };
        if value.is_err() {
            force(pid as i32);
        }

        // A descendant can still hold stderr after its parent exits. Keep the
        // watchdog active until the last reader finishes, with the PID reserved.
        let diagnostics = stderr
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default();
        let exited = wait_exited(pid, None);
        drop(done);
        (value, diagnostics, exited, watchdog.join().ok().flatten())
    });
    let status = child.wait()?;
    exited?;
    if let Some(kind) = killed {
        return Err(kind.into());
    }
    Ok((status, value?, diagnostics))
}

fn force(group: i32) {
    // SAFETY: the owner keeps the group leader unreaped until the watchdog joins.
    unsafe { kill(-group, SIGKILL) };
}

/// Returns why the group was killed, if it was. The channel disconnects when the child exits.
fn watch(
    group: i32,
    limit: Limit,
    stop: &impl Fn() -> bool,
    finished: &mpsc::Receiver<()>,
) -> Option<io::ErrorKind> {
    let deadline = match limit {
        Limit::Graceful(timeout) => Instant::now() + timeout,
        Limit::Strict(until) => until,
    };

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

    if matches!(limit, Limit::Strict(_)) {
        force(group);
        return Some(kind);
    }

    terminate(group);

    if matches!(
        finished.recv_timeout(KILL_GRACE),
        Err(mpsc::RecvTimeoutError::Timeout)
    ) {
        force(group);
    }

    Some(kind)
}
