//! Stream line output from a cancellable child process group.

use std::{
    io::{self, BufRead, BufReader},
    os::{
        fd::OwnedFd,
        unix::{net::UnixStream, process::CommandExt},
    },
    process::{Command, ExitStatus, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

const SIGTERM: i32 = 15;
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
