//! The calling thread's capability sets through `capget`/`capset` and `prctl`. Linux keeps
//! capabilities per thread, so each call here changes only the thread that makes it. Every
//! function is async-signal-safe: raw syscalls on stack data, errors read from `errno`.

use crate::syscall::check;
use std::io;

/// `CAP_SETPCAP`: needed to drop a capability from the bounding set.
pub(super) const CAP_SETPCAP: u32 = 8;
/// `CAP_SYS_NICE`: lets the kernel driver create a HIGH-priority GPU context.
pub(super) const CAP_SYS_NICE: u32 = 23;
/// `CAP_SYS_NICE` as a bit of a 64-bit capability set.
pub const NICE_BIT: u64 = 1 << CAP_SYS_NICE;

/// `_LINUX_CAPABILITY_VERSION_3`: two 32-bit words per set.
const VERSION_3: u32 = 0x2008_0522;
// linux/prctl.h options.
const PR_CAPBSET_DROP: i32 = 24;
const PR_CAP_AMBIENT: i32 = 47;
const PR_CAP_AMBIENT_CLEAR_ALL: usize = 4;

#[repr(C)]
struct Header {
    version: u32,
    pid: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Data {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

unsafe extern "C" {
    fn capget(header: *mut Header, data: *mut Data) -> i32;
    fn capset(header: *mut Header, data: *const Data) -> i32;
    fn prctl(option: i32, ...) -> i32;
}

/// One thread's effective, permitted and inheritable sets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Sets {
    pub effective: u64,
    pub permitted: u64,
    pub inheritable: u64,
}

/// The calling thread's sets.
pub(super) fn get() -> io::Result<Sets> {
    // PID zero selects the calling thread.
    let mut header = Header {
        version: VERSION_3,
        pid: 0,
    };
    let mut data = [Data::default(); 2];
    // SAFETY: version 3 reads two `Data` words into the array, which outlives the call.
    check(unsafe { capget(&mut header, data.as_mut_ptr()) })?;
    let join = |word: fn(&Data) -> u32| u64::from(word(&data[0])) | u64::from(word(&data[1])) << 32;

    Ok(Sets {
        effective: join(|data| data.effective),
        permitted: join(|data| data.permitted),
        inheritable: join(|data| data.inheritable),
    })
}

/// Replaces the calling thread's sets. Lowering is always allowed.
pub(super) fn set(sets: Sets) -> io::Result<()> {
    let mut header = Header {
        version: VERSION_3,
        pid: 0,
    };
    let split = |set: u64| [set as u32, (set >> 32) as u32];
    let [effective, permitted, inheritable] =
        [sets.effective, sets.permitted, sets.inheritable].map(split);
    let data = [0, 1].map(|word| Data {
        effective: effective[word],
        permitted: permitted[word],
        inheritable: inheritable[word],
    });
    // SAFETY: version 3 reads two `Data` words from the array, which outlives the call.
    check(unsafe { capset(&mut header, data.as_ptr()) })?;

    Ok(())
}

/// Empties the calling thread's ambient set.
pub(super) fn clear_ambient() -> io::Result<()> {
    // SAFETY: PR_CAP_AMBIENT_CLEAR_ALL takes scalar arguments; the rest are zero.
    check(unsafe {
        prctl(
            PR_CAP_AMBIENT,
            PR_CAP_AMBIENT_CLEAR_ALL,
            0usize,
            0usize,
            0usize,
        )
    })?;

    Ok(())
}

/// Removes `CAP_SYS_NICE` from the calling thread's ambient, effective and permitted sets
/// and empties its inheritable set; with `bounding` (needs `CAP_SETPCAP` in effective) also
/// from its bounding set, which caps what later execs of file-capability programs can gain.
pub(super) fn drop_nice(bounding: bool) -> io::Result<()> {
    clear_ambient()?;

    if bounding {
        // SAFETY: PR_CAPBSET_DROP takes the capability number; the rest are zero.
        check(unsafe {
            prctl(
                PR_CAPBSET_DROP,
                CAP_SYS_NICE as usize,
                0usize,
                0usize,
                0usize,
            )
        })?;
    }

    let sets = get()?;
    set(Sets {
        effective: sets.effective & !NICE_BIT,
        permitted: sets.permitted & !NICE_BIT,
        inheritable: 0,
    })
}

/// Startup on the only thread: empties ambient and inheritable and lowers `CAP_SYS_NICE`
/// out of effective, keeping it in permitted only.
pub(super) fn keep_permitted() -> io::Result<()> {
    clear_ambient()?;
    let sets = get()?;
    set(Sets {
        effective: sets.effective & !NICE_BIT,
        permitted: sets.permitted,
        inheritable: 0,
    })
}

/// Raises (`on`) or lowers `CAP_SYS_NICE` in the calling thread's effective set.
pub(super) fn nice_effective(on: bool) -> io::Result<()> {
    let sets = get()?;
    let effective = if on {
        sets.effective | NICE_BIT
    } else {
        sets.effective & !NICE_BIT
    };

    set(Sets { effective, ..sets })
}
