//! Isolated process proving that arming the headless loop's frame-callback timer, which runs on
//! every loop turn, allocates nothing. The rest of the loop needs a `Session`, which holds a
//! seat, a DRM card and evdev nodes, so it cannot run without those devices.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys::event::{Poll, Timer};
use wm_backend_loop::headless::arm_callbacks;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn arming_the_callback_timer_does_not_allocate() {
    let poll = Poll::new().expect("poll");
    let timer = Timer::registered(&poll, 1).expect("timer");
    let mut tick = 0;

    let before = allocation_totals();
    count_allocations(true);

    for turn in 0..100 {
        // Pending work arms the timer, the next turn without it disarms.
        arm_callbacks(&timer, &mut tick, 8_333_333, turn % 2 == 0).expect("arm");
        assert_eq!(tick != 0, turn % 2 == 0);
    }

    count_allocations(false);
    let after = allocation_totals();

    assert_eq!((after.0 - before.0, after.1 - before.1), (0, 0));
}
