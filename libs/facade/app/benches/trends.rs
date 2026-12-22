//! One frame of the four moving trend graphs of the task manager, on a quiet and on a busy
//! system. Run with `just bench stilra-app trends --counters`.

use std::time::Duration;
use stilra_app::ui::{
    Rect, Rgba, Shapes, Text, Theme, Widgets,
    widgets::{Sparkline, SparklineTrend},
};
use stilra_app::wl::Scale;
use stilra_microbench::{Bench, CountingAlloc, black_box};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const SAMPLES: u64 = 31;
const PLOT: Rect = Rect::new(0, 0, 600, 44);

/// Moves `trend` to `phase` of the step to its last sample.
fn step(trend: &mut SparklineTrend, load: fn(u64) -> f64, last: u64, phase: f64) {
    let samples = (last - SAMPLES..last).map(|i| (Duration::from_secs(2 * i), Some(load(i))));
    trend.update(samples, Duration::from_secs(4), phase);
}

fn main() {
    let mut bench = Bench::from_args();
    let theme = Theme::default();
    let mut text = Text::new("", "");
    let mut shapes = Shapes::default();
    let mut pixels = vec![0; (PLOT.width * PLOT.height) as usize];
    let quiet = |i: u64| 0.03 + 0.01 * (i % 3) as f64;
    let busy = |i: u64| 0.2 + 0.15 * (i * 7 % 5) as f64;

    for (name, load) in [
        ("trends/quiet", quiet as fn(u64) -> f64),
        ("trends/busy", busy),
    ] {
        let mut graph = Sparkline::default();
        let mut trends: [SparklineTrend; 4] = Default::default();
        for trend in &mut trends {
            step(trend, load, SAMPLES, 1.);
        }

        let mut phase = 0.;
        bench.run(name, || {
            phase = if phase >= 0.95 { 0.05 } else { phase + 0.05 };
            for trend in &mut trends {
                step(trend, load, SAMPLES + 1, phase);
                Widgets::new(&mut text, &theme, &mut shapes).draw(
                    &mut pixels,
                    PLOT,
                    Scale::ONE,
                    |brush| {
                        let color = Rgba::opaque(53, 132, 228);
                        graph.paint_trend(brush, PLOT, color, trend, 11);
                    },
                );
            }
            black_box(pixels[40])
        });
    }
}
