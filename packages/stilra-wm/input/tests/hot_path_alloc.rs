//! Isolated process proving per-event evdev filtering allocates nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys_display::evdev::{InputEvent, KEY_COUNT};
use wm_input::{key_state::KeyState, noop::is_noop};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_key_events_do_not_allocate() {
    let mut held = [0; KEY_COUNT];
    let (mut keys, _) = KeyState::from_device(&[0; KEY_COUNT / 8], &mut held);
    let event = |kind, code, value| InputEvent {
        kind,
        code,
        value,
        ..Default::default()
    };
    let batch = [
        event(1, 30, 1),
        event(0, 0, 0),
        event(1, 30, 0),
        event(0, 0, 0),
    ];
    let mut incomplete = false;
    let mut frame = || {
        assert!(!is_noop(&batch, &mut incomplete));
        for event in &batch {
            keys.record(event);
            keys.transition(event, &mut held);
        }

        assert_eq!(keys.release(&mut held).count(), 0);
    };

    // The first turn grows the reused buffers.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
