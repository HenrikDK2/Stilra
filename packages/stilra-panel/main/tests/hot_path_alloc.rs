//! Zero-allocation hot-path verification for `stilra-panel`:
//! - panel damage merging and repaint loop
//! - dashboard layout and hit-testing
//! - dashboard drawer paint (battery pill, CPU/RAM readings, sliders, toggles)
//! - calendar popup paint (month/year title, grid)
//! - ZeroTier UI lookup and height calculation

use stilra_microbench::CountingAlloc;
use stilra_panel::bench_api::{DamageBench, DashboardBench, ZeroTierBench};
use stilra_sys::bench_host::{allocation_totals, count_allocations};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

#[test]
fn panel_damage_and_dashboard_layout_allocate_zero() {
    let mut damage = DamageBench::default();
    let dashboard = DashboardBench::new();
    let zerotier = ZeroTierBench::new();

    let allocs = count_allocs(|| {
        for _ in 0..32 {
            assert!(damage.step() > 0);
            assert!(dashboard.layout_and_hit() > 0);
            assert!(zerotier.lookup_and_height() > 0);
        }
    });

    assert_eq!(
        allocs, 0,
        "panel damage, dashboard layout/hit, and ZeroTier lookup/height must allocate zero bytes, got {allocs} allocs"
    );
}

#[test]
fn dashboard_drawer_and_calendar_paint_allocate_zero() {
    let mut dashboard = DashboardBench::new();

    // Warm glyph and shape caches before steady-state allocation verification.
    let _ = dashboard.paint_drawer();
    let _ = dashboard.paint_calendar();

    let allocs = count_allocs(|| {
        for _ in 0..8 {
            let _ = dashboard.paint_drawer();
            let _ = dashboard.paint_calendar();
        }
    });

    assert_eq!(
        allocs, 0,
        "steady-state dashboard drawer and calendar paint must allocate zero bytes, got {allocs} allocs"
    );
}
