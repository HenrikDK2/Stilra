//! Frame-pointer stack walk bounded by the thread's own stack mapping.
use super::{DEPTH, STACK};
use stilra_sys::syscall::IoVec;

#[cfg(target_env = "gnu")]
unsafe extern "C" {
    fn pthread_self() -> usize;
    fn pthread_getattr_np(thread: usize, attributes: *mut [u64; 8]) -> i32;
    fn pthread_attr_getstack(
        attributes: *const [u64; 8],
        address: *mut *mut u8,
        size: *mut usize,
    ) -> i32;
    fn pthread_attr_destroy(attributes: *mut [u64; 8]) -> i32;
}

unsafe extern "C" {
    fn process_vm_readv(
        pid: i32,
        local: *const IoVec,
        local_count: usize,
        remote: *const IoVec,
        remote_count: usize,
        flags: usize,
    ) -> isize;
}

/// Stack extent of this thread, looked up once. Runs under `BUSY`, so the allocations
/// glibc makes while reading `/proc/self/maps` for the main thread are not sampled.
fn stack_bounds() -> (usize, usize) {
    let known = STACK.get();

    if known.1 != 0 {
        return known;
    }

    #[cfg(target_env = "gnu")]
    {
        let mut attributes = [0u64; 8];
        let mut address = std::ptr::null_mut();
        let mut size = 0;

        // SAFETY: `attributes` is large enough for `pthread_attr_t` (56 bytes) and is
        // destroyed after use; the out-pointers are valid for writes.
        let bounds = unsafe {
            if pthread_getattr_np(pthread_self(), &mut attributes) == 0 {
                let ok = pthread_attr_getstack(&attributes, &mut address, &mut size) == 0;
                pthread_attr_destroy(&mut attributes);
                ok.then(|| (address.addr(), address.addr() + size))
            } else {
                None
            }
        };

        // Remember failure too, so the lookup is not retried on every sample.
        STACK.set(bounds.unwrap_or((0, 1)));
    }

    #[cfg(not(target_env = "gnu"))]
    STACK.set((0, 1));

    STACK.get()
}

/// Walks the frame-pointer chain from the caller of the allocator, outermost last.
#[inline(never)]
pub(super) fn capture(frames: &mut [usize; DEPTH]) -> usize {
    let (low, high) = stack_bounds();
    let mut pointer: usize;

    // SAFETY: reads the frame register only.
    unsafe {
        std::arch::asm!("mov {}, rbp", out(reg) pointer, options(nomem, nostack, preserves_flags));
    }

    let mut depth = 0;
    let bounded = high > 1;

    while depth < DEPTH {
        if !pointer.is_multiple_of(8) || (bounded && (pointer < low || pointer + 16 > high)) {
            break;
        }

        let Some((next, returned)) = read_pair(pointer, bounded) else {
            break;
        };

        if returned == 0 {
            break;
        }

        frames[depth] = returned;
        depth += 1;

        if next <= pointer {
            break;
        }

        pointer = next;
    }

    depth
}

/// `(saved frame pointer, return address)` at `pointer`. Inside the thread's own stack mapping
/// the read is direct; when the extent is unknown the kernel validates it, so a stale
/// register fails with `EFAULT` instead of faulting.
fn read_pair(pointer: usize, bounded: bool) -> Option<(usize, usize)> {
    if bounded {
        // SAFETY: the caller checked that both words lie inside this thread's stack mapping.
        return Some(unsafe { (*(pointer as *const usize), *((pointer + 8) as *const usize)) });
    }

    let mut pair = [0usize; 2];
    let local = IoVec {
        ptr: pair.as_mut_ptr().cast(),
        len: 16,
    };

    let remote = IoVec {
        ptr: pointer as *mut _,
        len: 16,
    };

    // SAFETY: both iovecs describe 16 bytes; the local one is `pair`, the remote one is
    // validated by the kernel, which reads our own address space.
    let copied = unsafe { process_vm_readv(std::process::id() as i32, &local, 1, &remote, 1, 0) };

    (copied == 16).then_some((pair[0], pair[1]))
}
