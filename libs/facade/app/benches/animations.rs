//! `animations::duration` per call, config sources cached or reread.
//! Run with `just bench stilra-app`.

use std::{hint::black_box, time::Duration};
use stilra_app::animations;
use stilra_microbench::Bench;

fn main() {
    let mut bench = Bench::from_args();
    bench.run_switch("animations/duration", "animations-config-cache", || {
        black_box(animations::duration(black_box(Duration::from_millis(220))))
    });
}
