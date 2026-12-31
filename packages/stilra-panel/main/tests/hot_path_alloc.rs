//! Zero-allocation hot-path verification for `stilra-panel`:
//! - panel damage merging and repaint loop
//! - dashboard layout and hit-testing
//! - dashboard drawer paint (battery pill, CPU/RAM readings, sliders, toggles)
//! - calendar popup paint (month/year title, grid)
//! - ZeroTier UI lookup and height calculation
//! - rail hit-testing and steady-state rail paint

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

/// Runs sequentially in one test binary entry because `CountingAlloc` tracks
/// process-wide allocations and parallel test threads would otherwise perturb
/// the active counting window.
#[test]
fn panel_hot_paths_allocate_zero() {
    let mut damage = DamageBench::default();
    let mut dashboard = DashboardBench::new();
    let zerotier = ZeroTierBench::new();

    let layout_allocs = count_allocs(|| {
        for _ in 0..32 {
            assert!(damage.step() > 0);
            assert!(dashboard.layout_and_hit() > 0);
            assert!(zerotier.lookup_and_height() > 0);
        }
    });
    assert_eq!(
        layout_allocs, 0,
        "panel damage, dashboard layout/hit, and ZeroTier lookup/height must allocate zero bytes, got {layout_allocs} allocs"
    );

    // Warm glyph and shape caches before steady-state allocation verification.
    let _ = dashboard.paint_drawer();
    let _ = dashboard.paint_calendar();

    let paint_allocs = count_allocs(|| {
        for _ in 0..8 {
            let _ = dashboard.paint_drawer();
            let _ = dashboard.paint_calendar();
        }
    });
    assert_eq!(
        paint_allocs, 0,
        "steady-state dashboard drawer and calendar paint must allocate zero bytes, got {paint_allocs} allocs"
    );

    let mut content = panel_rail::content::Content::isolated_bench().expect("isolated bench");
    let desktop = panel_session::Desktop::default();
    let plan = panel_rail_tray::widgets::Plan {
        numbers: vec![1, 2, 3, 4],
        apps: Vec::new(),
        output: None,
    };
    let rail = panel_rail_tray::widgets::Rail::new(1080, plan, &desktop, &content.services);
    let preview = panel_rail::drop::Preview::default();
    let mut shapes = stilra_ui::Shapes::default();
    let width = panel_rail::paint::RAIL_WIDTH;
    let height = 1080;
    let mut pixels = vec![0u32; (width * height) as usize];

    // Warm glyph and shape caches before steady-state rail paint verification.
    {
        let mut painter = stilra_ui::Painter::new(&mut pixels, (width, height), 1, &mut shapes);
        panel_rail::paint::rail(
            &mut painter,
            (&rail, height),
            &mut content,
            None,
            false,
            (None, &preview),
        );
    }

    let rail_allocs = count_allocs(|| {
        for _ in 0..8 {
            let mut hits = 0usize;
            for widget in &rail.widgets {
                if widget.invisible() {
                    continue;
                }

                let (cx, cy) = widget.rect.center();
                if rail.hit(cx, cy).is_some() {
                    hits += 1;
                }
            }

            assert!(hits > 0);
            let mut painter = stilra_ui::Painter::new(&mut pixels, (width, height), 1, &mut shapes);
            panel_rail::paint::rail(
                &mut painter,
                (&rail, height),
                &mut content,
                None,
                false,
                (None, &preview),
            );
        }
    });
    assert_eq!(
        rail_allocs, 0,
        "steady-state rail hit-testing and paint must allocate zero bytes, got {rail_allocs} allocs"
    );
}
