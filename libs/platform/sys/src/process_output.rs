//! Stream line output from a cancellable child process group.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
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
const WNOHANG: i32 = 1;
const WAIT_TICK: Duration = Duration::from_millis(5);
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
    forced: AtomicBool,
    group: Mutex<Option<i32>>,
    runner: Mutex<()>,
}

impl ProcessOutput {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);

        if let Some(group) = *self.group.lock().unwrap() {
            self.signal(group);
        }
    }

    /// End the owned process group before the caller's shutdown deadline.
    /// Sticky forced cancellation also covers a child still being spawned.
    pub fn force_cancel(&self) {
        self.forced.store(true, Ordering::Relaxed);
        self.cancel();
    }

    fn signal(&self, group: i32) {
        let signal = if self.forced.load(Ordering::Relaxed) {
            SIGKILL
        } else {
            SIGTERM
        };
        // SAFETY: the group mutex prevents reaping until this owned leader is signaled.
        unsafe { kill(-group, signal) };
    }

    pub fn run(&self, command: Command, mut line: impl FnMut(&[u8])) -> io::Result<ExitStatus> {
        self.try_run(command, |bytes| {
            line(bytes);
            Ok(())
        })
    }

    /// Abort the group and reap its leader when the consumer rejects a line.
    /// Unlike explicit cancellation, a rejected line does not poison future runs.
    pub fn try_run(
        &self,
        mut command: Command,
        line: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<ExitStatus> {
        command.stdin(Stdio::null()).process_group(0);
        self.capture(command, line)
    }

    /// Supply one bounded credential line to a trusted child without a controlling
    /// terminal. The new session is also a fresh process group for cancellation.
    pub fn run_with_secret(
        &self,
        mut command: Command,
        secret: &crate::secret::SecretInput,
        mut line: impl FnMut(&[u8]),
    ) -> io::Result<ExitStatus> {
        let bytes = secret.text().as_bytes();
        // Pre-fill before spawning: strictly below Linux PIPE_BUF, including the newline.
        if bytes.is_empty() || bytes.len() >= 4096 {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let (reader, mut writer) = io::pipe()?;
        writer.write_all(bytes)?;
        writer.write_all(b"\n")?;
        drop(writer);
        command.stdin(reader);
        crate::inherit::new_session(&mut command);
        self.capture(command, |bytes| {
            line(bytes);
            Ok(())
        })
    }

    fn capture(
        &self,
        mut command: Command,
        mut line: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<ExitStatus> {
        let _runner = self
            .runner
            .try_lock()
            .map_err(|_| io::Error::other("A child is already running"))?;
        let (reader, writer) = UnixStream::pair()?;
        command
            .stdout(Stdio::from(OwnedFd::from(writer.try_clone()?)))
            .stderr(Stdio::from(OwnedFd::from(writer)));
        crate::event::unblock_termination_in_child(&mut command);
        crate::file_limit::restore_in_child(&mut command);

        if self.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }

        // Keep unprivileged helpers bound even if shutdown wins before group publication.
        let mut child = crate::inherit::spawn_bound(command)?;
        let pid = child.id();
        {
            let mut group = self.group.lock().unwrap();
            *group = Some(pid as i32);

            if self.cancelled.load(Ordering::Relaxed) {
                self.signal(pid as i32);
            }
        }

        // A child that ignores SIGTERM keeps the pipe open; escalate once cancelled.
        let mut cancelled_since = None;
        let result = read_lines(reader, &mut line, || {
            if self.cancelled.load(Ordering::Relaxed) {
                let since = *cancelled_since.get_or_insert_with(Instant::now);

                if since.elapsed() >= KILL_GRACE {
                    // SAFETY: the unreaped group leader keeps the group's PID reserved.
                    unsafe { kill(-(pid as i32), SIGKILL) };
                }
            }
        });

        if result.is_err() {
            terminate(pid as i32);
        }

        let exited = wait_exited(pid, || {
            result.is_err() || self.cancelled.load(Ordering::Relaxed)
        });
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

fn read_lines(
    reader: UnixStream,
    line: &mut impl FnMut(&[u8]) -> io::Result<()>,
    mut tick: impl FnMut(),
) -> io::Result<()> {
    reader.set_read_timeout(Some(STOP_TICK))?;
    let mut reader = BufReader::with_capacity(BUFFER, reader);
    let mut bytes = Vec::new();

    loop {
        // Cancellation must advance even while a child continuously emits output.
        tick();
        let available = match reader.fill_buf() {
            Ok(available) => available,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }

            Err(error) => return Err(error),
        };

        if available.is_empty() {
            if !bytes.is_empty() {
                line(&bytes)?;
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
            line(&bytes[..bytes.len() - 1])?;
            bytes.clear();
        }
    }
}

fn terminate(group: i32) {
    // SAFETY: group is the positive PID of an owned, unreaped process group leader.
    unsafe { kill(-group, SIGTERM) };
}

/// Wait for the child to exit, keeping its PID reserved. Once `terminating` reports
/// true the group has had SIGTERM; it gets SIGKILL after [`KILL_GRACE`].
fn wait_exited(pid: u32, terminating: impl Fn() -> bool) -> io::Result<()> {
    let mut since = None;

    loop {
        // siginfo_t is 128 bytes; si_pid at byte 16 stays zero while the child runs.
        let mut info = [0i32; 32];

        // SAFETY: info is writable siginfo storage. WNOWAIT keeps the child's PID reserved.
        let status = unsafe {
            waitid(
                P_PID,
                pid,
                info.as_mut_ptr().cast(),
                WEXITED | WNOWAIT | WNOHANG,
            )
        };

        if status == 0 && info[4] != 0 {
            return Ok(());
        }

        if status != 0 {
            let error = io::Error::last_os_error();

            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        } else if terminating() {
            let started = *since.get_or_insert_with(Instant::now);

            if started.elapsed() >= KILL_GRACE {
                // SAFETY: the unreaped group leader keeps the group's PID reserved.
                unsafe { kill(-(pid as i32), SIGKILL) };
            }
        }

        thread::sleep(WAIT_TICK);
    }
}

#[cfg(test)]
mod tests;
