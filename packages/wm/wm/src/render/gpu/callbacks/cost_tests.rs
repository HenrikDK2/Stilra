//! Production submission CPU cost; resources and cover are prepared outside timing.

use super::{submit, test_client::Wire};
use wm_core::layout::Rect;

fn fixture(windows: usize, waiters: usize) -> Wire {
    let mut wire = Wire::with_surfaces(windows);

    for index in windows - 1 - waiters..windows - 1 {
        wire.callback(index, 1);
        wire.commit(index);
    }

    // Apply the synchronized child's commit if it was among the waiters.
    wire.commit(0);
    let cover = wire
        .state
        .surfaces
        .iter()
        .rfind(|surface| surface.committed_callbacks == 0)
        .unwrap()
        .id;

    for surface in &mut wire.state.surfaces {
        surface.rect = Some(Rect::new(0, 0, 16, 16));
        surface.image_w = 16;
        surface.image_h = 16;
        surface.alpha = false;
        surface.border = false;
        surface.stack = i8::from(surface.id == cover);
        surface.stack_root = None;
    }

    wire.state.dirty.clear();
    assert!(!wire.state.pending_callbacks());
    assert_eq!(
        wire.state
            .surfaces
            .iter()
            .filter(|s| s.committed_callbacks != 0)
            .count(),
        waiters
    );
    wire
}

#[test]
#[ignore = "timing, run by hand"]
fn covered_callback_submission_cost() {
    for windows in [8, 100, 1000] {
        let iterations = if windows == 1000 { 200 } else { 2000 };

        for waiters in [0, 1, windows - 1] {
            let mut wire = fixture(windows, waiters);

            for dirty in [false, true] {
                if dirty {
                    wire.state.dirty.add(wire.state.bounds());
                }

                let mut samples: [f64; 5] = std::array::from_fn(|_| {
                    let start = stilra_sys::scheduling::thread_cpu_ns();

                    for _ in 0..iterations {
                        submit(std::hint::black_box(&mut wire.state));
                    }

                    let spent = stilra_sys::scheduling::thread_cpu_ns() - start;
                    spent as f64 / f64::from(iterations) / 1e3
                });
                samples.sort_by(f64::total_cmp);
                println!(
                    "callback submit: windows={windows} waiters={waiters} dirty={dirty} us={samples:?}"
                );
            }
        }
    }
}
