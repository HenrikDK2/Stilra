#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::time::Duration;
use stilra_ui::{Scale, Shapes, Theme, Widgets};

#[test]
fn logical_cpu_lines_match_the_labeled_scale_with_no_rule_below_zero() {
    let mut app = App::new(crate::Size::new(1276, 796));
    app.snapshot.detail.history = (0..=30)
        .map(|i| {
            Arc::new(DetailPoint {
                at: Duration::from_secs(i * 2),
                cores: (0u32..131)
                    .map(|id| (id, Some(f64::from(id.saturating_sub(128)) * 50.)))
                    .collect(),
                ..Default::default()
            })
        })
        .collect();
    app.snapshot.detail.current = app.snapshot.detail.history.last().unwrap().clone();
    app.switch(Hit::Performance);
    app.performance.offset = app.charts().max_scroll;
    let charts = app.charts();
    let cores = &charts.sections[1];
    let mut text = Text::hermetic();
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let bounds = charts.viewport.scaled(scale);
        let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
        widgets.draw(&mut pixels, charts.viewport, scale, |brush| {
            paint(
                brush,
                &app,
                &charts,
                app.performance.dashboard.as_ref().unwrap(),
                &mut Sparkline::default(),
            );
        });
        let at = |x: i32, y: i32| pixels[((y - bounds.y) * bounds.width + x - bounds.x) as usize];
        let last = Charts::plot(cores.cell(130));
        let scale_only = Rect::new(
            last.right(),
            last.y - 12,
            cores.axis_width,
            last.height + 24,
        );
        let mut partial = vec![0; pixels.len()];
        widgets.draw(&mut partial, charts.viewport, scale, |brush| {
            brush.painter.set_clip(scale_only);
            paint(
                brush,
                &app,
                &charts,
                app.performance.dashboard.as_ref().unwrap(),
                &mut Sparkline::default(),
            );
        });
        for i in 0..3 {
            let plot = Charts::plot(cores.cell(128 + i));
            let (x, middle) = plot.center();
            let y = scale.physical([plot.bottom() - 2, middle, plot.y + 2][i]);
            let ink = (y - 2..=y + 2).any(|line| at(scale.physical(x), line) >> 16 & 255 > 135);
            assert!(ink, "CPU {i} at {scale:?}");
            let axis =
                (scale.physical(last.right())..scale.physical(scale_only.right())).any(|x| {
                    (y - scale.physical(7)..y + scale.physical(7))
                        .any(|line| at(x, line) & 255 > 100)
                });
            assert!(axis, "missing tick {i} at {scale:?}");
            for x in scale.physical(scale_only.x)..scale.physical(scale_only.right()) {
                for line in y - scale.physical(7)..y + scale.physical(7) {
                    let index = ((line - bounds.y) * bounds.width + x - bounds.x) as usize;
                    assert_eq!(pixels[index], partial[index], "partial axis at {scale:?}");
                }
            }
        }
        let x = scale.physical(last.center().0);
        let baseline = scale.physical(last.bottom());
        let next = scale.physical(charts.sections[2].area.y + 8);
        assert!(
            (baseline + 2..next).all(|y| at(x, y) == 0),
            "extra rule below zero at {scale:?}"
        );
    }
}
