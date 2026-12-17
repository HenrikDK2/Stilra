//! Main-thread CPU of one `finish_dma_release` pass with many surfaces that each hold many
//! buffers. Run with `just bench wm release`.

use stilra_microbench::Bench;
use wm::testing::ReleaseLoad;

fn main() {
    let mut bench = Bench::from_args();

    for (surfaces, held) in [(50, 2000), (10, 100)] {
        let mut load = ReleaseLoad::new(surfaces, held);

        bench.run(&format!("release/{surfaces}-surfaces-{held}-held"), || {
            load.pass();
        });
    }
}
