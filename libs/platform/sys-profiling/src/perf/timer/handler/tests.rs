use super::{DEPTH, PAGE, walk};
use std::sync::atomic::{AtomicBool, Ordering};
use stilra_sys::syscall::{MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_READ, PROT_WRITE, mmap};

const MAP_FIXED: i32 = 0x10;

unsafe extern "C" {
    fn munmap(address: *mut std::ffi::c_void, len: usize) -> i32;
}

/// Two fresh read-write pages; the caller owns them.
fn two_pages() -> usize {
    // SAFETY: fresh private anonymous mapping.
    let base = unsafe {
        mmap(
            std::ptr::null_mut(),
            2 * PAGE,
            PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    assert_ne!(base as usize, MAP_FAILED);
    base as usize
}

/// Store the frame pair `(next, ret)` at `fp`.
fn frame(fp: usize, next: usize, ret: usize) {
    // SAFETY: callers pass 8-aligned addresses inside pages they mapped.
    unsafe {
        *(fp as *mut usize) = next;
        *((fp + 8) as *mut usize) = ret;
    }
}

#[test]
fn walks_a_chain_across_a_page_boundary() {
    let base = two_pages();
    let (first, second) = (base + PAGE - 16, base + PAGE + 64);
    frame(first, second, 0x1111);
    frame(second, 0, 0x2222);

    let mut out = [0; DEPTH];
    let count = walk(0x42, base as u64, first as u64, &mut out);

    assert_eq!(&out[..count], [0x42, 0x1111, 0x2222]);
    // SAFETY: unmapping the pages mapped above.
    unsafe { munmap(base as *mut _, 2 * PAGE) };
}

#[test]
fn a_frame_pointer_into_an_unmapped_page_ends_the_walk() {
    let base = two_pages();
    let first = base + PAGE - 16;
    frame(first, base + PAGE + 64, 0x1111);
    // SAFETY: drops the second page; the chain now points into unmapped memory.
    unsafe { munmap((base + PAGE) as *mut _, PAGE) };

    let mut out = [0; DEPTH];
    let count = walk(0x42, base as u64, first as u64, &mut out);

    assert_eq!(&out[..count], [0x42, 0x1111]);
    // SAFETY: unmapping the remaining first page.
    unsafe { munmap(base as *mut _, PAGE) };
}

/// Another thread unmapping and remapping the page that holds a frame while the walk
/// reads it: a check-then-dereference walk eventually faults, a kernel copy never does.
///
/// Runs in a child process: its busy threads would otherwise feed samples to the timer
/// sampler tests of this binary, which cover every thread of the process.
#[test]
fn a_stack_unmapped_mid_walk_never_faults() {
    if std::env::var_os("STILRA_WALK_RACE_CHILD").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "perf::timer::handler::tests::a_stack_unmapped_mid_walk_never_faults",
            ])
            .env("STILRA_WALK_RACE_CHILD", "1")
            .status()
            .unwrap();
        assert!(status.success(), "walk faulted: {status:?}");
        return;
    }

    let base = two_pages();
    let page = base + PAGE;
    let first = base + PAGE - 16;
    frame(first, page + 64, 0x1111);
    frame(page + 64, 0, 0x2222);
    let stop = AtomicBool::new(false);

    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                // SAFETY: toggles only the second page of the mapping above.
                unsafe {
                    munmap(page as *mut _, PAGE);
                    let again = mmap(
                        page as *mut _,
                        PAGE,
                        PROT_READ | PROT_WRITE,
                        MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED,
                        -1,
                        0,
                    );
                    assert_eq!(again as usize, page);
                }
                frame(page + 64, 0, 0x2222);
            }
        });

        let mut out = [0; DEPTH];
        for _ in 0..200_000 {
            let count = walk(0x42, base as u64, first as u64, &mut out);
            assert!((2..=3).contains(&count), "walk read a torn chain: {count}");
        }
        stop.store(true, Ordering::Relaxed);
    });

    // SAFETY: unmapping both pages mapped above.
    unsafe { munmap(base as *mut _, 2 * PAGE) };
}
