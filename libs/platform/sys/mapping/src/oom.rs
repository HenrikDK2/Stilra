//! OOM-killer preference: the compositor outlives its clients.
use std::{io, os::unix::process::CommandExt, process::Command};

/// `oom_score_adj` the compositor asks for itself. Lowering needs `CAP_SYS_RESOURCE`.
pub const COMPOSITOR_ADJUST: i32 = -500;
/// `oom_score_adj` of spawned clients, so the OOM killer picks them before the compositor
/// even when the compositor could not lower its own value.
pub const CLIENT_ADJUST: i32 = 200;

unsafe extern "C" {
    fn open(path: *const i8, flags: i32, ...) -> i32;
    fn write(fd: i32, buffer: *const std::ffi::c_void, count: usize) -> isize;
    fn close(fd: i32) -> i32;
}

const O_WRONLY: i32 = 1;
const O_CLOEXEC: i32 = 0o2_000_000;

/// Set the calling process's `oom_score_adj`.
pub fn set_own(value: i32) -> io::Result<()> {
    std::fs::write("/proc/self/oom_score_adj", value.to_string())
}

/// Current `oom_score_adj` of the calling process.
pub fn own() -> Option<i32> {
    std::fs::read_to_string("/proc/self/oom_score_adj")
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Give `command`'s child [`CLIENT_ADJUST`] unless it already inherits a higher value.
/// Raising the value needs no privilege, so this works where [`set_own`] fails.
pub fn raise_in_child(command: &mut Command) {
    // SAFETY: the closure uses only open, write and close on static data between
    // fork and exec, all async-signal-safe, and ignores every failure.
    unsafe {
        command.pre_exec(|| {
            let text = b"200\n";
            let fd = open(
                c"/proc/self/oom_score_adj".as_ptr().cast(),
                O_WRONLY | O_CLOEXEC,
            );

            if fd >= 0 {
                write(fd, text.as_ptr().cast(), text.len());
                close(fd);
            }

            Ok(())
        });
    }
}
