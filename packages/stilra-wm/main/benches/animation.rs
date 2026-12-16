//! Compositor CPU per animated frame: a workspace switch and a window open, each stepped
//! at 60 Hz of virtual time. The reported time covers the whole animation, so divide by
//! `FRAMES` for one frame. Run with `just bench wm animation`.

use std::time::Duration;
use stilra_microbench::Bench;
use wm::testing::{Control, Fixture};

const WINDOWS: usize = 6;
const FRAMES: u32 = 24;
const META: u32 = 125;
const KEY_1: u32 = 2;

fn steps(wm: &mut Fixture) {
    for _ in 0..FRAMES {
        wm.advance(Duration::from_micros(16_667));
    }
}

fn main() {
    let mut bench = Bench::from_args();
    let mut wm = Fixture::new();
    let client = wm.add_client();

    for index in 0..WINDOWS {
        wm.client(client)
            .create_window(&format!("w{index}"), 0x20_60_c0 + index as u32);
    }

    wm.advance(Duration::from_millis(400));
    let mut workspace = 0_u32;

    bench.run("animation/workspace-switch-24-frames", || {
        workspace ^= 1;
        wm.chord(&[META], KEY_1 + workspace);
        steps(&mut wm);
    });

    bench.run("animation/window-open-24-frames", || {
        wm.client(client).create_window("extra", 0x80_40_40);
        steps(&mut wm);
        wm.advance(Duration::from_millis(400));
    });
}
