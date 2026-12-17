//! `CAP_SYS_NICE` for the compositor's HIGH-priority Vulkan queue, held as briefly as
//! possible. NixOS's `stilra-wm` security wrapper (nix/modules/nixos.nix) execs the
//! compositor with it in the ambient, inheritable, permitted and effective sets. [`startup`]
//! runs while the process has one thread: it empties ambient and inheritable, so no child
//! can inherit the capability, and keeps it only in permitted. [`with_nice`] raises it into
//! effective on the calling thread around device creation; the device-creation thread and
//! threads it creates hold it until [`drop_nice`], which runs before any client. That
//! removes it from every thread before any client spawn, D-Bus or rtkit path. The bounding
//! set stays unchanged: the wrapper grants only `CAP_SYS_NICE`, never `CAP_SETPCAP`.
//!
//! ```no_run
//! stilra_sys::privilege::startup(true)?;
//! let created = stilra_sys::privilege::with_nice(|| "vkCreateDevice");
//! stilra_sys::privilege::drop_nice()?;
//! # Ok::<(), std::io::Error>(())
//! ```

mod broadcast;
mod caps;
mod tasks;
pub mod user_paths;

pub use caps::NICE_BIT;
pub use tasks::{TaskCaps, tasks};

use std::io;
use std::sync::atomic::{AtomicU8, Ordering};

/// Whether this process holds `CAP_SYS_NICE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nice {
    /// It never had it: launched without the wrapper, or `NoNewPrivileges` ignored the
    /// wrapper's file capabilities.
    Missing,
    /// Held in permitted for the HIGH-priority device; effective only inside [`with_nice`].
    Held,
    /// Dropped from every thread.
    Dropped,
}

static STATE: AtomicU8 = AtomicU8::new(0);
const MISSING: u8 = 0;
const HELD: u8 = 1;
const DROPPED: u8 = 2;

/// This process's `CAP_SYS_NICE` state.
pub fn nice() -> Nice {
    match STATE.load(Ordering::SeqCst) {
        HELD => Nice::Held,
        DROPPED => Nice::Dropped,
        _ => Nice::Missing,
    }
}

/// How [`drop_nice`] went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dropped {
    /// Other threads that were signalled to drop it.
    pub signalled: usize,
}

/// Empties the ambient and inheritable sets and keeps `CAP_SYS_NICE` in permitted only
/// when `keep` and the process has a single thread; otherwise drops it from every thread
/// at once. Call before anything can spawn a thread or a child.
pub fn startup(keep: bool) -> io::Result<Nice> {
    let held = caps::get()?.permitted & NICE_BIT != 0;

    if held && keep && single_threaded()? {
        caps::keep_permitted()?;
        STATE.store(HELD, Ordering::SeqCst);
    } else {
        broadcast::drop_everywhere()?;
        STATE.store(if held { DROPPED } else { MISSING }, Ordering::SeqCst);
    }

    Ok(nice())
}

/// Runs `action` with `CAP_SYS_NICE` in the calling thread's effective set while it is held,
/// lowering it again afterwards. The calling thread and threads `f` creates (Mesa's, inside
/// `vkCreateDevice`) hold it until [`drop_nice`], which runs before any client.
pub fn with_nice<T>(action: impl FnOnce() -> T) -> T {
    if nice() != Nice::Held {
        return action();
    }

    let raised = caps::nice_effective(true).is_ok();
    let value = action();

    if raised {
        // A failure leaves it effective until `drop_nice`, which verifies every set.
        let _ = caps::nice_effective(false);
    }

    value
}

/// Removes `CAP_SYS_NICE` from the effective, permitted, inheritable and ambient sets of
/// every thread, then verifies that through `/proc/self/task`. The bounding set is left
/// unchanged. Without the capability this only verifies.
pub fn drop_nice() -> io::Result<Dropped> {
    let signalled = broadcast::drop_everywhere()?;

    if nice() == Nice::Held {
        STATE.store(DROPPED, Ordering::SeqCst);
    }

    Ok(Dropped { signalled })
}

/// Whether this process has exactly one thread (`/proc/self/task` holds one entry).
pub fn single_threaded() -> io::Result<bool> {
    Ok(std::fs::read_dir("/proc/self/task")?.count() == 1)
}

/// Makes the process dumpable again once it holds no capability, so profilers and core
/// capture of the user's own session work as for any process. Refused while held.
pub fn restore_dumps() -> io::Result<()> {
    const PR_SET_DUMPABLE: i32 = 4;

    unsafe extern "C" {
        fn prctl(option: i32, ...) -> i32;
    }

    if nice() == Nice::Held {
        return Err(io::Error::other("CAP_SYS_NICE is still held"));
    }

    // SAFETY: PR_SET_DUMPABLE takes a scalar flag. All trailing arguments are zero.
    crate::syscall::check(unsafe { prctl(PR_SET_DUMPABLE, 1usize, 0usize, 0usize, 0usize) })?;
    Ok(())
}

/// Whether `NoNewPrivileges` is set, which makes exec ignore file capabilities.
pub fn no_new_privs() -> io::Result<bool> {
    const PR_GET_NO_NEW_PRIVS: i32 = 39;

    unsafe extern "C" {
        fn prctl(option: i32, ...) -> i32;
    }

    // SAFETY: PR_GET_NO_NEW_PRIVS takes no arguments; the rest are zero.
    let set = unsafe { prctl(PR_GET_NO_NEW_PRIVS, 0usize, 0usize, 0usize, 0usize) };
    Ok(crate::syscall::check(set)? == 1)
}

#[cfg(test)]
mod tests;
