#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::{DEFAULT_SIZE, Size};

pub(crate) fn fixture() -> App {
    let mut app = App::new(DEFAULT_SIZE);
    app.filter = 0;
    app.received(task_metrics::Snapshot {
        processes: (0..20)
            .map(|i| Process {
                kernel: false,
                parent_pid: 1,
                key: task_core::Key {
                    pid: 2_000_000 + i,
                    start_ticks: 12,
                },
                name: format!("Worker-{}", 2_000_000 + i),
                nice: 0,
                threads: 1,
                identity: None,
                packaged_component: false,
                leader_state: 'R',
                status: "Running",
                uid: stilra_sys::peercred::effective_uid(),
                scope: Scope::Application,
                cpu: Some(20. - f64::from(i)),
                memory: 4096,
                disk: None,
                network: None,
            })
            .collect(),
        ..task_metrics::Snapshot::default()
    });
    app.scroll.set_animate(false);
    app
}

#[test]
fn action_labels_fit_including_physical_glyph_margins() {
    let full = Layout::new(DEFAULT_SIZE);
    let compact = Layout::new(Size::new(480, 380));
    let labels = [
        ("Pause", full.pause, compact.pause),
        ("Resume", full.pause, compact.pause),
        ("Details", full.details, compact.details),
        ("End process", full.end, compact.end),
    ];
    let mut text = Text::hermetic();
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        for (label, area, small) in labels {
            let ActionContent {
                icon,
                caption,
                style,
            } = action_content(&mut text, scale, area, label);
            assert_eq!(caption.x - icon.right(), 8);
            assert!(caption.right() <= area.right());
            assert_eq!(
                text.line_end(label, style, caption, scale),
                label.len(),
                "{label} at {scale:?}"
            );
            let ActionContent { icon, caption, .. } =
                action_content(&mut text, scale, small, label);
            assert_eq!(icon, small);
            assert!(caption.is_empty());
        }
    }
}

#[test]
fn card_readings_keep_their_units_at_intermediate_widths() {
    let mut text = Text::hermetic();
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        for (width, size, value, unit) in [
            (72, 14, "999.4", "MB/s"),
            (72, 14, "128.0", "GB"),
            (126, 22, "100%", "15.99 GB VRAM"),
            (144, 26, "62%", "5.46 GB VRAM"),
            (169, 26, "100%", "15.99 GB VRAM"),
        ] {
            let line = Rect::new(13, 0, width, 28);
            let (style, suffix, area) =
                readings::reading_styles(&mut text, scale, line, value, unit, size);
            assert!(!area.is_empty(), "{width} {unit} at {scale:?}");
            assert_eq!(text.line_end(unit, suffix, area, scale), unit.len());
            assert_eq!(
                text.line_end(value, style, inset(line, 0, line.right() - area.x), scale),
                value.len()
            );
        }
    }
}

#[test]
fn logical_processor_heading_clears_the_pinned_toolbar_at_the_scroll_limit() {
    use crate::metrics::DetailPoint;
    use std::sync::Arc;
    use stilra_ui::{Shapes, Theme, Widgets};
    let mut text = Text::hermetic();
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    for size in [Size::new(1276, 796), DEFAULT_SIZE] {
        let mut app = App::new(size);
        let sample = Arc::new(DetailPoint {
            cores: (0..3).map(|id| (id, Some(12.))).collect(),
            ..Default::default()
        });
        app.snapshot.detail.current = sample.clone();
        app.snapshot.detail.history.push(sample);
        app.switch(Hit::Performance);
        app.performance.offset = app.charts().max_scroll;
        let charts = app.charts();
        let strip = Rect::new(charts.viewport.x, charts.viewport.y, 180, 36);
        for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
            let frame = strip.scaled(scale);
            let mut pixels = vec![0; (frame.width * frame.height) as usize];
            widgets.draw(&mut pixels, strip, scale, |brush| {
                performance::paint(brush, &mut app)
            });
            let ink: Vec<_> = pixels
                .chunks_exact(frame.width as usize)
                .enumerate()
                .filter_map(|(y, row)| {
                    row.iter()
                        .any(|pixel| pixel & 255 > 140)
                        .then_some(y as i32)
                })
                .collect();
            assert!(
                ink.len() as i32 >= scale.physical(11),
                "{size:?} {scale:?}: {ink:?}"
            );
            assert!(ink[0] >= scale.physical(8), "{size:?} {scale:?}: {ink:?}");
            assert!(ink.last().unwrap() < &(frame.height - 2));
        }
    }
}

#[test]
fn compact_timeline_titles_and_axes_fit_above_the_footer_at_end() {
    for size in [Size::new(480, 380), Size::new(590, 576)] {
        let mut app = App::new(size);
        app.switch(Hit::Performance);
        app.performance.offset = app.charts().max_scroll;
        let charts = app.charts();
        let section = charts.sections.last().unwrap();
        let first = if size.width == 480 {
            section.count - section.columns
        } else {
            0
        };
        assert!(section.cell(first).y >= charts.viewport.y + 8, "{size:?}");
        assert!(section.cell(section.count - 1).bottom() + 36 <= charts.viewport.bottom());
    }
}

#[test]
fn scrolling_shows_a_temporary_overlay_without_reflow_in_both_views() {
    use stilra_ui::{Shapes, Theme, Widgets};
    let mut text = Text::hermetic();
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    for graph in [false, true] {
        let mut app = crate::tests::fixture();
        if graph {
            app.switch(Hit::Performance);
        }
        let layout = app.layout;
        let view = if graph {
            app.charts().viewport
        } else {
            layout.list
        };
        let x = if graph {
            view.right() + 6
        } else {
            view.right() - 8
        };
        let strip = Rect::new(x - 4, view.y, 12, view.height);
        let mut sample = |app: &mut App, clock| {
            app.animate(clock);
            let mut pixels = vec![0; (strip.width * strip.height) as usize];
            let layout = app.layout;
            widgets.draw(&mut pixels, strip, Scale::ONE, |brush| {
                draw(brush, app, &layout)
            });
            pixels
        };
        let initial = sample(&mut app, 0);
        let bright = |pixel: &u32| pixel & 255 > 75;
        assert!(!initial.iter().any(bright));
        if graph {
            app.performance.offset = app.charts().max_scroll;
        } else {
            app.reveal(19);
        }
        let active = sample(&mut app, 10_000_000);
        let idle = sample(&mut app, 2_000_000_000);
        assert!(active.iter().any(bright), "graph {graph}");
        assert!(!idle.iter().any(bright));
        for (i, (a, b)) in active.iter().zip(idle).enumerate() {
            if !(4..8).contains(&(i % 12)) {
                assert_eq!(*a, b);
            }
        }
        assert_eq!(layout.list, app.layout.list);
        assert_eq!(layout.cards, app.layout.cards);
    }
}

mod formatting;
mod trends;

#[test]
fn hover_damage_covers_changed_pixels_and_restores_the_previous_row() {
    use stilra_ui::{Shapes, Theme, Widgets};
    let mut text = Text::hermetic();
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let mut app = crate::tests::fixture();
        app.filter = 1;
        app.snapshot.processes[0].name = "Long application name ".repeat(9);
        app.rebuild(true);
        app.resize(Size::new(480, 400));
        app.select(1, stilra_app::keymap::NONE);
        app.layout.scroll_px = 7;
        let layout = app.layout;
        let bounds = layout.bounds.scaled(scale);
        let mut before = vec![0; (bounds.width * bounds.height) as usize];
        let mut previous = Hit::None;
        let mut last_tip = Rect::default();
        for hover in [Hit::None, Hit::Row(0), Hit::Row(1), Hit::None] {
            app.hover = hover;
            let mut pixels = vec![0; before.len()];
            let tip = Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                &mut pixels,
                layout.bounds,
                scale,
                |brush| draw(brush, &mut app, &layout),
            );
            if previous != hover {
                let area = task_views::layout::hover_rows(&layout, previous, hover);
                assert!(!area.is_empty() && area.height <= 2 * layout.row_h);
                if hover == Hit::Row(0) {
                    assert!(!tip.is_empty());
                }

                let damage = task_views::layout::hover_damage(layout.bounds, area, last_tip, tip)
                    .scaled(scale);
                assert_ne!(before, pixels);
                for (i, (a, b)) in before.iter().zip(&pixels).enumerate() {
                    if a != b {
                        let (x, y) = (i as i32 % bounds.width, i as i32 / bounds.width);
                        assert!(
                            damage.contains(x, y),
                            "{units}: ({x},{y}) outside {damage:?}"
                        );
                    }
                }
            }
            previous = hover;
            before = pixels;
            last_tip = tip;
        }
    }
}
