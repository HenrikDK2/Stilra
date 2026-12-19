//! Survive SIGBUS while writing into a peer's shared mapping.
//!
//! A peer may shrink the file behind a `MAP_SHARED` mapping at any time; a
//! write past the new end raises SIGBUS. While a [`FaultGuard`] covers a
//! range, the SIGBUS handler replaces that whole range with private anonymous
//! pages, records the fault and returns: the faulting write retries into
//! harmless memory and [`FaultGuard::finish`] reports the truncation. Faults
//! outside every guard go to the previous handler unchanged, or to the action a
//! later SIGBUS owner registered through [`chain_fallback`] instead of replacing ours.

use std::{
    ffi::c_void,
    io,
    marker::PhantomData,
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicPtr, AtomicU8, AtomicUsize, Ordering, fence},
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

const FREE: u8 = 0;
const CLAIMED: u8 = 1;
const READY: u8 = 2;
const CLOSING: u8 = 3;

/// One guarded address range. `state` transitions `FREE -> CLAIMED -> READY -> CLOSING -> FREE`,
/// and `readers` pins a `READY` entry while `on_bus` inspects or remaps it so `Drop` never
/// releases the mapping or recycles the slot under an active handler.
struct Entry {
    state: AtomicU8,
    readers: AtomicUsize,
    base: AtomicUsize,
    len: AtomicUsize,
    faulted: AtomicBool,
    /// Optional mapping-wide flag, borrowed until the guard and pinned handlers finish.
    shared_fault: AtomicPtr<AtomicBool>,
}

impl Entry {
    const fn free() -> Self {
        Self {
            state: AtomicU8::new(FREE),
            readers: AtomicUsize::new(0),
            base: AtomicUsize::new(0),
            len: AtomicUsize::new(0),
            faulted: AtomicBool::new(false),
            shared_fault: AtomicPtr::new(ptr::null_mut()),
        }
    }
}

static ENTRIES: [Entry; GUARDS] = [const { Entry::free() }; GUARDS];

/// SIGBUS action in place before ours, for faults no guard covers.
static PREVIOUS: OnceLock<io::Result<SignalAction>> = OnceLock::new();

/// Action registered after ours by [`chain_fallback`] (the console fault handler); it
/// takes unguarded faults in place of [`PREVIOUS`]. Leaked, so the handler may read it.
static FALLBACK: AtomicPtr<SignalAction> = AtomicPtr::new(ptr::null_mut());

/// Writes into `[base, base + len)` survive truncation of the backing file while this lives.
pub struct FaultGuard<'a> {
    entry: Option<&'static Entry>,
    shared_fault: Option<&'a AtomicBool>,
    /// The guarded mapping must outlive the guard.
    _mapping: PhantomData<&'a ()>,
}

impl<'a> FaultGuard<'a> {
    /// Guard a live mapping range; installs the SIGBUS handler on first use. Owners
    /// use [`FaultGuard::with_fault`] so a fault poisons the whole mapping.
    #[cfg(test)]
    pub(crate) fn new(base: *mut c_void, len: usize) -> io::Result<Self> {
        Self::register(base, len, None)
    }

    /// Share a permanent fault marker with every reader of this mapping. The
    /// handler marks it before replacing pages, including when another guard
    /// covers the same address range or the caller unwinds without `finish`.
    pub(crate) fn with_fault(
        base: *mut c_void,
        len: usize,
        faulted: &'a AtomicBool,
    ) -> io::Result<Self> {
        Self::register(base, len, Some(faulted))
    }

    fn register(
        base: *mut c_void,
        len: usize,
        shared_fault: Option<&'a AtomicBool>,
    ) -> io::Result<Self> {
        install()?;

        let entry = ENTRIES
            .iter()
            .find(|entry| {
                entry
                    .state
                    .compare_exchange(FREE, CLAIMED, Ordering::Acquire, Ordering::Relaxed)
                    .is_ok()
            })
            .ok_or_else(|| io::Error::other("too many fault guards"))?;

        // Publish base and len before READY so a pinned handler always sees a consistent pair.
        entry.faulted.store(false, Ordering::Relaxed);
        entry.shared_fault.store(
            shared_fault.map_or(ptr::null_mut(), |flag| ptr::from_ref(flag).cast_mut()),
            Ordering::Relaxed,
        );
        entry.base.store(base as usize, Ordering::Relaxed);
        entry.len.store(len, Ordering::Relaxed);
        entry.state.store(READY, Ordering::Release);

        Ok(Self {
            entry: Some(entry),
            shared_fault,
            _mapping: PhantomData,
        })
    }

    /// End the guard; `Err` when the file shrank under a write, after which the
    /// mapping holds private pages and must be dropped.
    pub fn finish(mut self) -> io::Result<()> {
        // Complete the guarded accesses before checking a mapping-wide fault.
        fence(Ordering::AcqRel);
        if self.close() {
            return Err(io::Error::other("shared buffer truncated during write"));
        }

        Ok(())
    }

    /// Stop new handlers, drain those already pinned, and read the outcome before
    /// making the entry reusable. A handler cannot set a fault after this check.
    fn close(&mut self) -> bool {
        let Some(entry) = self.entry.take() else {
            return false;
        };
        // Pair with the handler's pin and recheck in one total order: either
        // we see its pin, or it sees CLOSING before reading borrowed pointers.
        entry.state.store(CLOSING, Ordering::SeqCst);

        while entry.readers.load(Ordering::SeqCst) != 0 {
            std::hint::spin_loop();
        }

        let faulted = entry.faulted.load(Ordering::Acquire)
            || self
                .shared_fault
                .is_some_and(|flag| flag.load(Ordering::Acquire));
        entry.state.store(FREE, Ordering::Release);
        faulted
    }
}

impl Drop for FaultGuard<'_> {
    fn drop(&mut self) {
        self.close();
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

/// Make `action` the SIGBUS handler for faults no guard covers, keeping the guard
/// handler installed. Another SIGBUS owner calls this instead of `sigaction`, which
/// would silently disarm every guard and let a peer's truncation kill the process.
pub(crate) fn chain_fallback(action: SignalAction) -> io::Result<()> {
    install()?;
    // A replaced fallback stays leaked too: a handler running now may still read it.
    FALLBACK.store(Box::into_raw(Box::new(action)), Ordering::Release);

    Ok(())
}

/// SIGBUS handler. Uses only atomics, `mmap` and `sigaction`, which are async-signal-safe.
extern "C" fn on_bus(_signal: i32, info: *const u8, _context: *mut c_void) {
    // SAFETY: with SA_SIGINFO the kernel passes a valid siginfo_t; si_addr is
    // the faulting address at this x86_64 offset.
    let address = unsafe { info.add(SIGINFO_ADDRESS).cast::<usize>().read_unaligned() };

    for entry in &ENTRIES {
        if entry.state.load(Ordering::Acquire) != READY {
            continue;
        }

        entry.readers.fetch_add(1, Ordering::SeqCst);

        if entry.state.load(Ordering::SeqCst) != READY {
            entry.readers.fetch_sub(1, Ordering::Release);
            continue;
        }

        let base = entry.base.load(Ordering::Relaxed);
        let len = entry.len.load(Ordering::Relaxed);

        if address < base || address - base >= len {
            entry.readers.fetch_sub(1, Ordering::Release);
            continue;
        }

        // Publish the permanent failure before any reader can see replacement
        // pages. This also covers other guards and callbacks that unwind.
        let shared_fault = entry.shared_fault.load(Ordering::Relaxed);
        if !shared_fault.is_null() {
            // SAFETY: the live guard borrows this flag. `readers` pins the entry
            // until this handler finishes, and the guard's drop waits for us.
            unsafe { &*shared_fault }.store(true, Ordering::SeqCst);
        }
        entry.faulted.store(true, Ordering::Release);

        // SAFETY: the entry is pinned by `readers > 0`, so the guard's owner keeps
        // `[base, base + len)` mapped until we release it; MAP_FIXED swaps the pages
        // in place so the retrying write lands in private zero pages.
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

        let ok = replaced as isize != -1;
        entry.readers.fetch_sub(1, Ordering::Release);

        if ok {
            return;
        }

        break;
    }

    // Not a guarded write: restore the fallback (or previous) action and return. The
    // fault repeats at once and that handler (or the default) takes it.
    let fallback = FALLBACK.load(Ordering::Acquire);

    if !fallback.is_null() {
        // SAFETY: `chain_fallback` leaked this initialized action; it is never freed.
        unsafe {
            sigaction(SIGBUS, fallback, ptr::null_mut());
        }
    } else if let Some(Ok(previous)) = PREVIOUS.get() {
        // SAFETY: `previous` is the initialized action sigaction returned at install.
        unsafe {
            sigaction(SIGBUS, previous, ptr::null_mut());
        }
    }
}
