use std::{
    ffi::c_void,
    io::{self, Read},
    os::{
        fd::AsRawFd,
        unix::{net::UnixStream, process::CommandExt},
    },
    process::Command,
    thread,
};

use crate::syscall::{check, setsid};

const CLOSE_RANGE_CLOEXEC: u32 = 4;
const MSG_NOSIGNAL: i32 = 0x4000;

unsafe extern "C" {
    fn _Fork() -> i32;
    fn getpid() -> i32;
    fn close(fd: i32) -> i32;
    fn close_range(first: u32, last: u32, flags: u32) -> i32;
    fn send(fd: i32, buf: *const u8, len: usize, flags: i32) -> isize;
    fn read(fd: i32, buf: *mut c_void, len: usize) -> isize;
    fn _exit(status: i32) -> !;
}

/// Start an orphan in a new session. Run `prepare` with its PID before it execs.
/// Stdio is set by the caller. All other descriptors close on exec.
pub fn spawn_orphan(
    mut command: Command,
    prepare: impl FnOnce(u32) + Send + 'static,
) -> io::Result<()> {
    crate::event::restore_signals_in_child(&mut command);
    crate::file_limit::restore_in_child(&mut command);
    let (mut parent, child) = UnixStream::pair()?;
    let parent_fd = parent.as_raw_fd();
    let worker = thread::Builder::new()
        .name("app-scope".into())
        .spawn(move || {
            let mut bytes = [0; 4];

            if parent.read_exact(&mut bytes).is_ok() {
                prepare(u32::from_ne_bytes(bytes));
            }
        })?;

    // SAFETY: this pre-exec hook owns the child socket. The worker keeps the
    // peer open until it reads the PID. Only async-signal-safe calls run after
    // fork, using stack buffers, and the intermediate child exits via _exit.
    unsafe {
        command.pre_exec(move || {
            close(parent_fd);
            check(setsid())?;
            check(close_range(3, u32::MAX, CLOSE_RANGE_CLOEXEC))?;

            if check(_Fork())? != 0 {
                _exit(0);
            }

            let fd = child.as_raw_fd();
            let pid = getpid().to_ne_bytes();

            if send(fd, pid.as_ptr(), pid.len(), MSG_NOSIGNAL) == pid.len() as isize {
                let mut byte = 0u8;

                while read(fd, std::ptr::from_mut(&mut byte).cast(), 1) < 0
                    && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
                {
                }
            }

            Ok(())
        });
    }

    let result = command.spawn();
    drop(command);
    let prepared = worker.join();
    result?.wait()?;

    prepared.map_err(|_| io::Error::other("App scope worker panicked"))
}
