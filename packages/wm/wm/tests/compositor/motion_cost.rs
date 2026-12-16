//! Main-thread CPU per pointer motion through the real device path, each followed by the
//! product loop's tail (commits, prepare-draw, draw, flush), with windows open.
//!
//! `cargo test --release -p wm --test compositor motion_cost -- --ignored --nocapture`
//!
//! The fixture's clock is virtual and stands still here, so motion coalescing holds every
//! motion after the first: the figure is the compositor's own per-event cost, not the
//! clients'.

use std::time::Duration;
use wm::testing::{Control, Fixture, Input};

const WINDOWS: usize = 8;
const EVENTS: u32 = 20_000;

#[test]
#[ignore = "timing, run by hand"]
fn motion_cpu_per_event() {
    let mut wm = Fixture::new();
    let client = wm.add_client();

    for index in 0..WINDOWS {
        wm.client(client)
            .create_window(&format!("w{index}"), 0x20_60_c0 + index as u32);
    }

    wm.advance(Duration::from_millis(50));
    let [x, y, w, h] = wm.window("w0").rect.expect("laid out");

    let mut samples = Vec::new();

    for _round in 0..5 {
        let start = stilra_sys::scheduling::thread_cpu_ns();

        for step in 0..EVENTS {
            let dx = f64::from(step % (w as u32 - 20).max(1));
            wm.input(Input::PointerTo {
                x: f64::from(x + 10) + dx,
                y: f64::from(y + h / 2),
            });
        }

        let spent = stilra_sys::scheduling::thread_cpu_ns() - start;
        samples.push(spent as f64 / f64::from(EVENTS) / 1e3);
    }

    samples.sort_by(f64::total_cmp);
    println!(
        "motion: {WINDOWS} windows, median {:.2} us CPU per event (best {:.2}, worst {:.2})",
        samples[2], samples[0], samples[4]
    );
}
