//! Stream line output from a cancellable child process group.

use std::{
    io::{self, BufRead, BufReader, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Command, ExitStatus, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

mod timeout;

pub use timeout::{read_until, run_timeout, run_timeout_stdin};

const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;
/// From SIGTERM to SIGKILL. This crate's own tests wait it out, so they use a shorter one.
const KILL_GRACE: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 1000 });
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
/// use stilra_sys_proc::process_output::ProcessOutput;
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
        command: Command,
        line: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<ExitStatus> {
        self.try_run_checked(command, line, || Ok(()))
    }

    /// Check this invocation before spawning and while reading or waiting for exit.
    /// A failed check stops and reaps only this child; later commands remain usable.
    /// Explicit cancellation of the owner remains sticky.
    pub fn try_run_checked(
        &self,
        mut command: Command,
        line: impl FnMut(&[u8]) -> io::Result<()>,
        check: impl FnMut() -> io::Result<()>,
    ) -> io::Result<ExitStatus> {
        // A new session is also a new process group, and leaves no controlling
        // terminal: a helper writing to the tty would otherwise stop on SIGTTOU.
        command.stdin(Stdio::null());
        stilra_sys::inherit::new_session(&mut command);
        self.capture(command, line, check)
    }

    /// Supply one bounded credential line to a trusted child without a controlling
    /// terminal. The new session is also a fresh process group for cancellation.
    pub fn run_with_secret(
        &self,
        mut command: Command,
        secret: &stilra_sys::secret::SecretInput,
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
        stilra_sys::inherit::new_session(&mut command);
        self.capture(
            command,
            |bytes| {
                line(bytes);
                Ok(())
            },
            || Ok(()),
        )
    }

    fn capture(
        &self,
        mut command: Command,
        mut line: impl FnMut(&[u8]) -> io::Result<()>,
        mut check: impl FnMut() -> io::Result<()>,
    ) -> io::Result<ExitStatus> {
        let _runner = self
            .runner
            .try_lock()
            .map_err(|_| io::Error::other("A child is already running"))?;
        let (reader, writer) = UnixStream::pair()?;
        command
            .stdout(Stdio::from(OwnedFd::from(writer.try_clone()?)))
            .stderr(Stdio::from(OwnedFd::from(writer)));
        stilra_sys::event::restore_signals_in_child(&mut command);
        stilra_sys::event::unblock_termination_in_child(&mut command);
        stilra_sys::file_limit::restore_in_child(&mut command);

        self.check(&mut check)?;

        // Keep unprivileged helpers bound even if shutdown wins before group publication.
        let mut child = stilra_sys::inherit::spawn_bound(command)?;
        let pid = child.id();
        {
            let mut group = self.group.lock().unwrap();
            *group = Some(pid as i32);

            if self.cancelled.load(Ordering::Relaxed) {
                self.signal(pid as i32);
            }
        }

        let mut aborted = None;
        let mut stopping_since = None;
        let mut stopping = || {
            if aborted.is_none() {
                aborted = self.check(&mut check).err();
            }

            if aborted.is_some() {
                let since = stopping_since.get_or_insert_with(|| {
                    terminate(pid as i32);
                    Instant::now()
                });

                if since.elapsed() >= KILL_GRACE {
                    // SAFETY: the unreaped leader keeps the group's PID reserved.
                    unsafe { kill(-(pid as i32), SIGKILL) };
                }
            }

            aborted.is_some()
        };
        let result = read_lines(reader, &mut line, || !stopping());

        if result.is_err() {
            terminate(pid as i32);
        }

        let exited = wait_exited(pid, Some(&mut || result.is_err() || stopping()));
        *self.group.lock().unwrap() = None;
        let status = child.wait();
        exited?;

        if let Some(error) = aborted {
            return Err(error);
        }

        result?;

        if self.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }

        status
    }

    fn check(&self, check: &mut impl FnMut() -> io::Result<()>) -> io::Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err(io::Error::from(io::ErrorKind::Interrupted))
        } else {
            check()
        }
    }
}

fn read_lines(
    reader: UnixStream,
    line: &mut impl FnMut(&[u8]) -> io::Result<()>,
    mut tick: impl FnMut() -> bool,
) -> io::Result<()> {
    reader.set_read_timeout(Some(STOP_TICK))?;
    let mut reader = BufReader::with_capacity(BUFFER, reader);
    let mut bytes = Vec::new();

    loop {
        // Cancellation must advance even while a child continuously emits output.
        let active = tick();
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
            if active && !bytes.is_empty() {
                line(&bytes)?;
            }

            return Ok(());
        }

        if !active {
            // Keep draining while the owned group stops, without delivering more lines.
            bytes.clear();
            let length = available.len();
            reader.consume(length);
            continue;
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
/// With a separate watchdog, block until exit instead of polling for cancellation.
fn wait_exited(pid: u32, mut terminating: Option<&mut dyn FnMut() -> bool>) -> io::Result<()> {
    let mode = if terminating.is_some() { WNOHANG } else { 0 };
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
                WEXITED | WNOWAIT | mode,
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
            continue;
        }

        if terminating.as_mut().is_some_and(|check| check()) {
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
