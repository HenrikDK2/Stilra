//! Microbenchmarks for stilra-panel hot paths: damage merging, dashboard layout/paint,
//! calendar paint, and ZeroTier UI lookup/paint.
//! Run with `cargo bench -p stilra-panel --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_panel::bench_api::{DamageBench, DashboardBench, ZeroTierBench};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();
    let mut damage = DamageBench::default();
    let mut dashboard = DashboardBench::new();
    let mut zerotier = ZeroTierBench::new();

    // Warm glyph/shape caches before steady-state measurement.
    let _ = dashboard.paint_drawer();
    let _ = dashboard.paint_calendar();
    let _ = zerotier.paint_members();
    let _ = zerotier.paint_peers();

    bench.run("panel/damage_clips_24", || black_box(damage.step()));
    bench.run("dashboard/layout_and_hit", || {
        black_box(dashboard.layout_and_hit())
    });
    bench.run("dashboard/paint_drawer", || {
        black_box(dashboard.paint_drawer())
    });
    bench.run("dashboard/paint_calendar", || {
        black_box(dashboard.paint_calendar())
    });
    bench.run("zerotier/lookup_and_height_16", || {
        black_box(zerotier.lookup_and_height())
    });
    bench.run("zerotier/paint_members_16", || {
        black_box(zerotier.paint_members())
    });
    bench.run("zerotier/paint_peers_16", || {
        black_box(zerotier.paint_peers())
    });
}
