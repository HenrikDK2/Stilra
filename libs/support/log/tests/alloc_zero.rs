//! Isolated process proving zero heap allocations on hot logging/diagnostics paths.

use std::{fmt::Write as _, io};
use stilra_log::{ErrorChain, StallGuard, dropped_count, flight};
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

struct StackBuffer {
    buf: [u8; 256],
    len: usize,
}

impl StackBuffer {
    const fn new() -> Self {
        Self {
            buf: [0; 256],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap()
    }
}

impl std::fmt::Write for StackBuffer {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let avail = self.buf.len() - self.len;
        let copy = text.len().min(avail);
        self.buf[self.len..self.len + copy].copy_from_slice(&text.as_bytes()[..copy]);
        self.len += copy;
        Ok(())
    }
}

#[derive(Debug)]
struct NestedError {
    label: &'static str,
    source: io::Error,
}

impl std::fmt::Display for NestedError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.label)
    }
}

impl std::error::Error for NestedError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

fn measure_allocs(work: impl FnOnce()) -> (u64, u64) {
    let before = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let after = allocation_totals();
    (after.0 - before.0, after.1 - before.1)
}

#[test]
fn hot_diagnostic_paths_perform_zero_heap_allocations() {
    // 1. Flight recorder: 1,000 records wrapping the fixed ring perform 0 heap allocations.
    flight::record("warmup", "init", 0, 0, "warm");
    let (flight_allocs, flight_bytes) = measure_allocs(|| {
        for index in 0..1_000u64 {
            flight::record(
                "kms",
                "page_flip",
                index,
                index * 2,
                "steady-state frame commit detail",
            );
        }
    });
    assert_eq!(
        (flight_allocs, flight_bytes),
        (0, 0),
        "flight::record allocated on hot path"
    );

    // 2. StallGuard fast path: 1,000 start+drop cycles below threshold perform 0 heap allocations.
    let (stall_allocs, stall_bytes) = measure_allocs(|| {
        for _ in 0..1_000 {
            let guard = StallGuard::start("renderer", "frame_submit", 60_000);
            std::hint::black_box(guard.elapsed_ms());
        }
    });
    assert_eq!(
        (stall_allocs, stall_bytes),
        (0, 0),
        "StallGuard fast path allocated"
    );

    // 3. ErrorChain formatting into a stack buffer performs 0 heap allocations.
    let err = NestedError {
        label: "open drm card",
        source: io::Error::from_raw_os_error(13),
    };
    let mut stack = StackBuffer::new();
    let (chain_allocs, chain_bytes) = measure_allocs(|| {
        for _ in 0..100 {
            stack.len = 0;
            let _ok = write!(stack, "{}", ErrorChain(&err)).is_ok();
        }
    });
    assert_eq!(
        (chain_allocs, chain_bytes),
        (0, 0),
        "ErrorChain formatting allocated"
    );
    assert!(stack.as_str().contains("open drm card -> "));
    assert!(stack.as_str().contains("(os error 13)"));

    // 4. Repeat suppression storm: after initial emission, suppressed repeats perform 0 allocations.
    let _logs = stilra_log::init_stderr("alloc-test");
    stilra_log::error!("kms", "repeated fault");
    let (storm_allocs, storm_bytes) = measure_allocs(|| {
        for _ in 0..1_000 {
            stilra_log::error!("kms", "repeated fault");
        }
    });
    assert_eq!(
        (storm_allocs, storm_bytes),
        (0, 0),
        "suppressed repeat log storm allocated"
    );
    assert_eq!(dropped_count(), 0);
}
