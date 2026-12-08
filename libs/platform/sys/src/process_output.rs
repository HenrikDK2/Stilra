//! Stream line output from a cancellable child process group.

use std::{
    io::{self, BufRead, BufReader, Read},
    os::{
        fd::OwnedFd,
        unix::{net::UnixStream, process::CommandExt},
    },
    process::{Command, ExitStatus, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;
const KILL_GRACE: Duration = Duration::from_secs(1);
const STOP_TICK: Duration = Duration::from_millis(25);
const P_PID: i32 = 1;
const WEXITED: i32 = 4;
const WNOWAIT: i32 = 0x01000000;
const BUFFER: usize = 64 * 1024;

unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
    fn waitid(kind: i32, pid: u32, info: *mut core::ffi::c_void, options: i32) -> i32;
}

/// Sticky cancellation and process group ownership across sequential commands.
///
/// ```no_run
/// use std::process::Command;
/// use stilra_sys::process_output::ProcessOutput;
/// let output = ProcessOutput::default();
/// output.run(Command::new("date"), |line| eprintln!("{}", String::from_utf8_lossy(line)))?;
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Default)]
pub struct ProcessOutput {
    cancelled: AtomicBool,
    group: Mutex<Option<i32>>,
    runner: Mutex<()>,
}

impl ProcessOutput {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);

        if let Some(group) = *self.group.lock().unwrap() {
            terminate(group);
        }
    }

    pub fn run(&self, mut command: Command, mut line: impl FnMut(&[u8])) -> io::Result<ExitStatus> {
        let _runner = self
            .runner
            .try_lock()
            .map_err(|_| io::Error::other("A child is already running"))?;
        let (reader, writer) = UnixStream::pair()?;
        command
            .stdin(Stdio::null())
            .stdout(Stdio::from(OwnedFd::from(writer.try_clone()?)))
            .stderr(Stdio::from(OwnedFd::from(writer)))
            .process_group(0);
        crate::event::unblock_termination_in_child(&mut command);

        if self.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }

        let mut child = command.spawn()?;
        let pid = child.id();
        {
            let mut group = self.group.lock().unwrap();
            *group = Some(pid as i32);

            if self.cancelled.load(Ordering::Relaxed) {
                terminate(pid as i32);
            }
        }

        drop(command);

        let result = read_lines(reader, &mut line);

        if result.is_err() {
            terminate(pid as i32);
        }

        let exited = wait_exited(pid);
        *self.group.lock().unwrap() = None;
        let status = child.wait();
        exited?;
        result?;

        if self.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }

        status
    }
}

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

        let exited = wait_exited(pid);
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

fn read_lines(reader: UnixStream, line: &mut impl FnMut(&[u8])) -> io::Result<()> {
    let mut reader = BufReader::with_capacity(BUFFER, reader);
    let mut bytes = Vec::new();

    loop {
        let available = reader.fill_buf()?;

        if available.is_empty() {
            if !bytes.is_empty() {
                line(&bytes);
            }

            return Ok(());
        }

        let newline = available.iter().position(|&byte| byte == b'\n');
        let length = newline.map_or(available.len(), |end| end + 1);

        if bytes.len() + length > BUFFER {
            return Err(io::Error::other("Child output line exceeds 64 KiB"));
        }

        bytes.extend_from_slice(&available[..length]);
        reader.consume(length);

        if newline.is_some() {
            line(&bytes[..bytes.len() - 1]);
            bytes.clear();
        }
    }
}

fn terminate(group: i32) {
    // SAFETY: group is the positive PID of an owned, unreaped process group leader.
    unsafe { kill(-group, SIGTERM) };
}

fn wait_exited(pid: u32) -> io::Result<()> {
    loop {
        // SAFETY: Linux permits null siginfo. WNOWAIT keeps the child's PID reserved.
        if unsafe { waitid(P_PID, pid, core::ptr::null_mut(), WEXITED | WNOWAIT) } == 0 {
            return Ok(());
        }

        let error = io::Error::last_os_error();

        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);

        command
    }

    #[test]
    fn captures_output_and_status() {
        let (status, out) =
            run_timeout(shell("printf hello"), Duration::from_secs(5), || false, 3).unwrap();
        assert!(status.success());
        assert_eq!(out, b"hel");
    }

    #[test]
    fn timeout_escalates_past_ignored_sigterm() {
        let start = Instant::now();
        let error = run_timeout(
            shell("trap '' TERM; while :; do sleep 1; done"),
            Duration::from_millis(100),
            || false,
            0,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn stop_kills_the_group() {
        let flag = AtomicBool::new(false);
        let start = Instant::now();
        let error = thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(100));
                flag.store(true, Ordering::Relaxed);
            });
            run_timeout(
                shell("sleep 30"),
                Duration::from_secs(30),
                || flag.load(Ordering::Relaxed),
                1,
            )
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
