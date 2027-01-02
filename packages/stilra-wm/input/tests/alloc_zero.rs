//! Isolated process proving the per-event pointer and key paths allocate nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys_display::evdev::{InputEvent, KEY_COUNT};
use wm_input::key_state::{Held, KeyState, Record};
use wm_input::space;
use wm_output::{outputs::Output, outputs::pack, scale::Scale};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_motion_and_key_events_do_not_allocate() {
    // The third output sits diagonally, so a motion towards it walks the route cache.
    let mut outputs = [
        Output::new(1, 800, 600),
        Output::new(2, 1200, 900),
        Output::new(3, 800, 600),
    ];
    outputs[1].position = (800, 0);
    outputs[1].scale = Scale::from_120(180);
    outputs[2].position = (3000, 2000);
    pack(&mut outputs);

    let mut held: Held = [0; KEY_COUNT];
    let (mut keys, _) = KeyState::from_device(&[0; KEY_COUNT / 8], &mut held);
    let mut press = InputEvent {
        kind: 1,
        code: 30,
        value: 1,
        ..InputEvent::default()
    };

    let mut events = || {
        for delta in [(1.0, 0.0), (900.0, 5.0), (0.0, 4000.0), (-5000.0, -5000.0)] {
            let from = (799.0, 300.0);
            let to = space::pointer_moved_by(&outputs, from, delta);
            let logical = space::canvas_to_logical(&outputs, to);
            space::logical_to_canvas(&outputs, logical);
            space::logical_delta(&outputs, from, to);
        }

        assert!(!space::logical_bounds(&outputs).is_empty());

        for value in [1, 0] {
            press.value = value;
            assert!(keys.record(&press) == Record::Dispatch);
            assert!(keys.transition(&press, &mut held));
        }

        assert_eq!(keys.release(&mut held).count(), 0);
    };

    // The route cache is built by the first motion that needs it.
    events();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| events());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
