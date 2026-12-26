//! Open-file limit of the calling process.
use std::{
    fs::File,
    io,
    os::unix::process::CommandExt,
    process::Command,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

const RLIMIT_NOFILE: i32 = 7;
/// Kernel ceiling when `/proc/sys/fs/nr_open` cannot be read.
const DEFAULT_NR_OPEN: u64 = 1 << 20;

#[repr(C)]
struct Limit {
    soft: u64,
    hard: u64,
}

unsafe extern "C" {
    fn getrlimit(resource: i32, limit: *mut Limit) -> i32;
    fn setrlimit(resource: i32, limit: *const Limit) -> i32;
}

/// Soft limit before [`raise_to_hard`], or zero while unraised.
static ORIGINAL_SOFT: AtomicU64 = AtomicU64::new(0);

fn current() -> io::Result<Limit> {
    let mut limit = Limit { soft: 0, hard: 0 };

    // SAFETY: limit is writable storage for the Linux rlimit structure.
    if unsafe { getrlimit(RLIMIT_NOFILE, &mut limit) } != 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(limit)
}

/// Raise the soft `RLIMIT_NOFILE` towards the hard limit and return the new soft limit.
///
/// An unlimited hard limit is clamped to the kernel's `nr_open`, which the kernel
/// requires. Children spawned through this crate get the original soft limit back.
///
/// ```
/// let soft = stilra_sys_runtime::file_limit::raise_to_hard().unwrap();
/// assert!(soft >= 3);
/// ```
pub fn raise_to_hard() -> io::Result<u64> {
    let mut limit = current()?;
    let ceiling = std::fs::read_to_string("/proc/sys/fs/nr_open")
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(DEFAULT_NR_OPEN);
    let original = limit.soft;
    *SPARE.lock().unwrap_or_else(PoisonError::into_inner) = File::open("/dev/null").ok();
    limit.soft = limit.hard.min(ceiling).max(original);

    // SAFETY: limit holds initialized values with soft <= hard.
    if unsafe { setrlimit(RLIMIT_NOFILE, &limit) } != 0 {
        return Err(io::Error::last_os_error());
    }

    ORIGINAL_SOFT.store(original, Ordering::Relaxed);

    Ok(limit.soft)
}

const EMFILE: i32 = 24;
const ENFILE: i32 = 23;
const ENOMEM: i32 = 12;
const ENOBUFS: i32 = 105;

/// A descriptor held back so one connection can be accepted and dropped when
/// the process runs out of descriptors.
static SPARE: Mutex<Option<File>> = Mutex::new(None);
/// The spare descriptor is in use elsewhere; [`restock`] opens another.
static SPENT: AtomicBool = AtomicBool::new(false);
/// Seconds since the epoch of the last logged shed, to rate-limit the log.
static LAST_LOGGED: AtomicU64 = AtomicU64::new(0);

/// Whether `error` means the process or system is out of descriptors or memory.
pub fn exhausted(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(EMFILE | ENFILE | ENOMEM | ENOBUFS)
    )
}

/// Drain one pending connection after [`exhausted`] by freeing the spare
/// descriptor, accepting, and dropping the result. A level-triggered listener then
/// stops reporting readiness instead of spinning. Returns whether to log it, at
/// most once a second; errors if even that accept fails.
///
/// ```
/// use stilra_sys_runtime::file_limit::shed;
/// assert!(shed(|| Ok::<_, std::io::Error>(())).is_ok());
/// ```
pub fn shed<T>(accept: impl FnOnce() -> io::Result<T>) -> io::Result<bool> {
    let mut spare = SPARE.lock().unwrap_or_else(PoisonError::into_inner);
    drop(spare.take());
    // Dropping the accepted connection returns its descriptor before the spare is rebuilt.
    let accepted = accept().map(drop);
    *spare = File::open("/dev/null").ok();
    SPENT.store(spare.is_none(), Ordering::Relaxed);
    accepted?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());

    Ok(LAST_LOGGED.swap(now, Ordering::Relaxed) != now)
}

/// Run `open`, which takes one descriptor, once more on the spare one if it fails.
/// For a descriptor the process cannot go on without; call [`restock`] afterwards.
///
/// ```
/// use stilra_sys_runtime::file_limit::with_spare;
/// assert!(with_spare(|| std::fs::File::open("/dev/null")).is_ok());
/// ```
pub fn with_spare<T>(mut open: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let error = match open() {
        Ok(opened) => return Ok(opened),
        Err(error) => error,
    };

    if SPARE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .is_none()
    {
        return Err(error);
    }

    SPENT.store(true, Ordering::Relaxed);
    open()
}

/// Hold a descriptor back again after [`with_spare`] used it. Costs one load otherwise.
pub fn restock() {
    if !SPENT.load(Ordering::Relaxed) {
        return;
    }

    let mut spare = SPARE.lock().unwrap_or_else(PoisonError::into_inner);

    if spare.is_none() {
        *spare = File::open("/dev/null").ok();
    }

    SPENT.store(spare.is_none(), Ordering::Relaxed);
}

/// Current soft `RLIMIT_NOFILE`.
pub fn soft() -> io::Result<u64> {
    current().map(|limit| limit.soft)
}

/// Give `command` the soft limit this process had before [`raise_to_hard`].
///
/// ```
/// let mut command = std::process::Command::new("true");
/// stilra_sys_runtime::file_limit::restore_in_child(&mut command);
/// assert!(command.status().unwrap().success());
/// ```
pub fn restore_in_child(command: &mut Command) {
    // SAFETY: the closure uses only atomics and getrlimit/setrlimit, which are
    // async-signal-safe, with a stack structure.
    unsafe {
        command.pre_exec(|| {
            let original = ORIGINAL_SOFT.load(Ordering::Relaxed);
            let mut limit = Limit { soft: 0, hard: 0 };

            if original != 0 && getrlimit(RLIMIT_NOFILE, &mut limit) == 0 && limit.soft > original {
                limit.soft = original;
                setrlimit(RLIMIT_NOFILE, &limit);
            }

            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_needed_descriptor_uses_the_spare_and_restocking_waits_for_a_free_one() {
        const CHILD: &str = "STILRA_SPARE_FILE_CHILD";

        if std::env::var_os(CHILD).is_none() {
            let result = Command::new("sh")
                .args(["-c", "ulimit -n 64 && exec \"$@\"", "spare-file"])
                .arg(std::env::current_exe().unwrap())
                .args(["spare_and_restocking", "--test-threads=1"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let output = String::from_utf8_lossy(&result.stdout);
            assert!(output.contains("running 1 test"), "{output}");
            assert!(result.status.success(), "{output}");
            return;
        }

        raise_to_hard().unwrap();
        let open = || File::open("/dev/null");
        let mut held = Vec::new();
        while let Ok(file) = open() {
            held.push(file);
        }

        let needed = with_spare(open).unwrap();
        assert!(exhausted(&with_spare(open).unwrap_err()));
        restock();
        assert!(with_spare(open).is_err(), "there is nothing to hold back");

        drop(needed);
        restock();
        assert!(open().is_err(), "the freed descriptor is held back");
        with_spare(open).unwrap();
        drop(held);
    }

    #[test]
    fn children_get_the_original_soft_limit_back() {
        let before = soft().unwrap();
        raise_to_hard().unwrap();
        let mut command = Command::new("sh");
        command.args(["-c", "ulimit -n"]);
        restore_in_child(&mut command);
        let output = command.output().unwrap();
        let child: u64 = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap();

        assert_eq!(child, before);
    }
}
