//! Survive SIGBUS while writing into a peer's shared mapping.
//!
//! A peer may shrink the file behind a `MAP_SHARED` mapping at any time; a
//! write past the new end raises SIGBUS. While a [`FaultGuard`] covers a
//! range, the SIGBUS handler replaces that whole range with private anonymous
//! pages, records the fault and returns: the faulting write retries into
//! harmless memory and [`FaultGuard::finish`] reports the truncation. Faults
//! outside every guard go to the previous handler unchanged.

use std::{
    ffi::c_void,
    io,
    marker::PhantomData,
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use crate::{
    event::{SignalAction, SignalSet, sigaction},
    syscall::{check, mmap},
};

const SIGBUS: i32 = 7;

// asm-generic/signal-defs.h sigaction flags.
const SA_SIGINFO: u32 = 4;
const SA_ONSTACK: u32 = 0x0800_0000;

// asm-generic/mman-common.h protection and mapping flags.
const PROT_READ_WRITE: i32 = 3;
const MAP_PRIVATE: i32 = 2;
const MAP_FIXED: i32 = 0x10;
const MAP_ANONYMOUS: i32 = 0x20;

/// Byte offset of `si_addr` in x86_64 `siginfo_t`.
const SIGINFO_ADDRESS: usize = 16;

/// Ranges guarded at once; one per concurrent copy job is plenty.
const GUARDS: usize = 32;

/// One guarded address range; `base` 0 marks a free entry.
struct Entry {
    base: AtomicUsize,
    len: AtomicUsize,
    faulted: AtomicBool,
}

impl Entry {
    const fn free() -> Self {
        Self {
            base: AtomicUsize::new(0),
            len: AtomicUsize::new(0),
            faulted: AtomicBool::new(false),
        }
    }
}

static ENTRIES: [Entry; GUARDS] = [const { Entry::free() }; GUARDS];

/// SIGBUS action in place before ours, for faults no guard covers.
static PREVIOUS: OnceLock<io::Result<SignalAction>> = OnceLock::new();

/// Writes into `[base, base + len)` survive truncation of the backing file while this lives.
pub struct FaultGuard<'a> {
    entry: &'static Entry,
    /// The guarded mapping must outlive the guard.
    _mapping: PhantomData<&'a ()>,
}

impl FaultGuard<'_> {
    /// Guard a live mapping range; installs the SIGBUS handler on first use.
    pub(crate) fn new(base: *mut c_void, len: usize) -> io::Result<Self> {
        install()?;

        let entry = ENTRIES
            .iter()
            .find(|entry| {
                entry
                    .base
                    .compare_exchange(0, usize::MAX, Ordering::Acquire, Ordering::Relaxed)
                    .is_ok()
            })
            .ok_or_else(|| io::Error::other("too many fault guards"))?;

        // Publish the length before the real base, so the handler never pairs
        // a matching base with a stale length.
        entry.faulted.store(false, Ordering::Relaxed);
        entry.len.store(len, Ordering::Relaxed);
        entry.base.store(base as usize, Ordering::Release);

        Ok(Self {
            entry,
            _mapping: PhantomData,
        })
    }

    /// End the guard; `Err` when the file shrank under a write, after which the
    /// mapping holds private pages and must be dropped.
    pub fn finish(self) -> io::Result<()> {
        if self.entry.faulted.load(Ordering::Acquire) {
            return Err(io::Error::other("shared buffer truncated during write"));
        }

        Ok(())
    }
}

impl Drop for FaultGuard<'_> {
    fn drop(&mut self) {
        self.entry.base.store(0, Ordering::Release);
    }
}

/// Install the guard handler once, keeping the previous action for other faults.
fn install() -> io::Result<()> {
    let installed = PREVIOUS.get_or_init(|| {
        let action = SignalAction {
            handler: on_bus as extern "C" fn(i32, *const u8, *mut c_void) as usize,
            mask: SignalSet::default(),
            flags: SA_SIGINFO | SA_ONSTACK,
            restorer: 0,
        };

        let mut previous = SignalAction {
            handler: 0,
            mask: SignalSet::default(),
            flags: 0,
            restorer: 0,
        };

        // SAFETY: both pointers reference initialized glibc sigaction storage
        // that lives for the call.
        check(unsafe { sigaction(SIGBUS, &action, &mut previous) })?;

        Ok(previous)
    });

    match installed {
        Ok(_) => Ok(()),
        Err(error) => Err(io::Error::new(error.kind(), error.to_string())),
    }
}

/// SIGBUS handler. Uses only atomics, `mmap` and `sigaction`, which are async-signal-safe.
extern "C" fn on_bus(_signal: i32, info: *const u8, _context: *mut c_void) {
    // SAFETY: with SA_SIGINFO the kernel passes a valid siginfo_t; si_addr is
    // the faulting address at this x86_64 offset.
    let address = unsafe { info.add(SIGINFO_ADDRESS).cast::<usize>().read_unaligned() };

    for entry in &ENTRIES {
        let base = entry.base.load(Ordering::Acquire);
        let len = entry.len.load(Ordering::Relaxed);

        if base == 0 || base == usize::MAX || address < base || address - base >= len {
            continue;
        }

        // SAFETY: the guard's owner keeps [base, base + len) mapped and only writes
        // to it through raw pointers; MAP_FIXED swaps the pages in place, so those
        // writes land in private zero pages instead of faulting.
        let replaced = unsafe {
            mmap(
                base as *mut c_void,
                len,
                PROT_READ_WRITE,
                MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
                -1,
                0,
            )
        };

        if replaced as isize != -1 {
            entry.faulted.store(true, Ordering::Release);
            return;
        }

        break;
    }

    // Not a guarded write: restore the previous action and return. The fault
    // repeats at once and the previous handler (or the default) takes it.
    if let Some(Ok(previous)) = PREVIOUS.get() {
        // SAFETY: `previous` is the initialized action sigaction returned at install.
        unsafe {
            sigaction(SIGBUS, previous, ptr::null_mut());
        }
    }
}
