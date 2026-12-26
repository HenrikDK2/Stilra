//! Run with `cargo nextest run -p stilra-wm --test pointer_gap --no-capture`.
//! Report latency for comparisons on the same host. Only allocation and motion
//! semantics are assertions, independent of CPU speed.
use std::hint::black_box;
use std::time::Instant;
use stilra_test::AllocationProbe;
use wm_input::space::pointer_moved_by;
use wm_output::outputs::{Output, pack};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

#[test]
fn repeated_motion_along_a_blocked_edge_allocates_nothing() {
    const EVENTS: u32 = 2_000;
    for (count, staggered) in [(2, false), (10, false), (10, true)] {
        // Neighbours face each other, but no other output covers the first
        // 200 rows. Distant pairs require the connectivity cache.
        let mut outputs: Vec<_> = (0..count)
            .map(|index| {
                let mut output = Output::new(index + 1, 800, 600);
                let y = if staggered {
                    index as i32 * 300
                } else {
                    i32::from(index > 0) * 200
                };

                output.position = (index as i32 * 1000, y);
                output
            })
            .collect();
        pack(&mut outputs);
        let step = |point| pointer_moved_by(black_box(&outputs), point, (2., 1.));
        assert_eq!(step((799., 100.)), (799., 101.));

        let mut times = [0; 7];
        for elapsed in &mut times {
            let start = Instant::now();
            AllocationProbe::reset();
            for index in 0..EVENTS {
                let y = 100. + f64::from(index % 50);
                assert_eq!(step((799., y)), (799., y + 1.));
            }

            *elapsed = start.elapsed().as_nanos() / u128::from(EVENTS);
            assert_eq!(AllocationProbe::largest(), Some(0));
        }

        times.sort_unstable();
        eprintln!(
            "{count} displays, staggered={staggered}, 7 × {EVENTS} events, median {} ns/event, no allocations",
            times[3]
        );
    }
}
