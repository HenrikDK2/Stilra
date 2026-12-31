//! Portal picker hot paths: layout, pointer hit testing, card list and repaint.
//! Run with `cargo bench -p wm-portal-picker-ui --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use wm_portal_picker_ui::bench_api::PickerBench;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();
    let mut picker = PickerBench::new();

    // Warm glyph and shape caches before steady-state measurement.
    let _ = picker.paint_windows();

    bench.run("picker/layout_and_hit_144", || {
        black_box(picker.layout_and_hit())
    });
    bench.run("picker/empty_hit_144", || black_box(picker.empty_hit()));
    bench.run("picker/visible_cards_24", || {
        black_box(picker.visible_cards())
    });
    bench.run("picker/paint_windows_24", || {
        black_box(picker.paint_windows())
    });
}
