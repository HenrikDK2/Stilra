//! One `FontIndex::discover()`; run it twice under one `XDG_CACHE_HOME` for
//! cold then warm, e.g. `strace -f -c -e trace=file target/release/examples/font_scan`.

use std::time::Instant;
use stilra_font::FontIndex;

fn main() {
    let start = Instant::now();
    let index = FontIndex::discover();

    println!(
        "discover {:.0} us, Noto Sans {}",
        start.elapsed().as_secs_f64() * 1e6,
        index.resolve("Noto Sans", "Regular").is_some()
    );
}
