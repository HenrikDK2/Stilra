//! Main-thread CPU per pointer motion through the real device path, with windows open.
//! Run with `just bench wm`.
//!
//! The fixture's clock is virtual and stands still here, so motion coalescing holds every
//! motion after the first: the figure is the compositor's own per-event cost, not the
//! clients'.

use std::time::Duration;
use stilra_journey::testing::{Control, Fixture, Input};
use stilra_microbench::Bench;

const WINDOWS: usize = 8;

fn main() {
    let mut bench = Bench::from_args();
    let mut wm = Fixture::new();
    let client = wm.add_client();

    for index in 0..WINDOWS {
        wm.client(client)
            .create_window(&format!("w{index}"), 0x20_60_c0 + index as u32);
    }

    wm.advance(Duration::from_millis(50));
    let [x, y, w, h] = wm.window("w0").rect.expect("laid out");
    let mut step = 0_u32;

    bench.run("motion/pointer-event-8-windows", || {
        let dx = f64::from(step % (w as u32 - 20).max(1));
        step = step.wrapping_add(1);
        wm.input(Input::PointerTo {
            x: f64::from(x + 10) + dx,
            y: f64::from(y + h / 2),
        });
    });
}
