use super::*;
use crate::{
    metrics::{DetailPoint, Point},
    motion::Motion,
};
use std::{sync::Arc, time::Duration};
use stilra_ui::{Shapes, Widgets};

const SECOND: u64 = 1_000_000_000;

fn append(app: &mut App, second: u64, cpu: Option<f64>) {
    let mut snapshot = app.snapshot.clone();
    snapshot.current = Point {
        cpu,
        ..Point::default()
    };
    let detail = &mut snapshot.detail;
    detail.current = Arc::new(DetailPoint {
        at: Duration::from_secs(second),
        summary: snapshot.current,
        ..Default::default()
    });
    detail.history.push(detail.current.clone());
    snapshot.history = detail
        .history
        .iter()
        .filter(|p| second - p.at.as_secs() <= 60)
        .map(|p| p.summary)
        .collect();
    app.received(snapshot);
}

fn plot(app: &mut App, scale: Scale) -> Vec<u32> {
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let cards = app.layout.cards;
    let card = cards[0].inset(1);
    let area = card.place(card.width, if card.height < 66 { 18 } else { 48 }, 0., 1.);
    let size = area.scaled(scale);
    let mut pixels = vec![0; (size.width * size.height) as usize];
    Widgets::new(&mut text, &theme, &mut shapes).draw(&mut pixels, area, scale, |brush| {
        cards::paint(brush, app, cards);
    });
    pixels
}

#[test]
fn first_available_rate_fills_the_card_without_leaking_past_rounded_corners() {
    for size in [DEFAULT_SIZE, Size::new(480, 380)] {
        for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
            let mut app = App::new(size);
            append(&mut app, 0, None);
            let empty = plot(&mut app, scale);
            append(&mut app, 2, Some(0.));
            let first = plot(&mut app, scale);
            let width = app.layout.cards[0].inset(1).scaled(scale).width as usize;
            let has_line = |x: usize| {
                (x..first.len())
                    .step_by(width)
                    .any(|i| first[i] != empty[i])
            };
            let inset = scale.physical(12) as usize;
            assert!((inset..width - inset).all(has_line), "{size:?} {scale:?}");
            assert_eq!(first.last(), empty.last());
            assert_eq!(first[first.len() - width], empty[first.len() - width]);
            append(&mut app, 4, Some(90.));
            let second = plot(&mut app, scale);
            for x in inset..width - inset {
                assert!(
                    (x..second.len())
                        .step_by(width)
                        .any(|i| second[i] != empty[i])
                );
            }
        }
    }
}

#[test]
fn new_peak_and_rolling_history_move_continuously_between_samples() {
    for count in [3, 31] {
        let mut app = App::new(DEFAULT_SIZE);
        app.motion = Motion::new(120_000_000);
        for i in 0..count {
            append(&mut app, i * 2, Some([25., 70., 10.][i as usize % 3]));
        }
        app.animate(0);
        let before = plot(&mut app, Scale::ONE);
        append(&mut app, count * 2, Some(95.));
        assert!(app.animate(SECOND * 2));
        assert_eq!(plot(&mut app, Scale::ONE), before);
        assert!(app.animate(SECOND * 2 + 300_000_000));
        let middle = plot(&mut app, Scale::ONE);
        assert_ne!(middle, before);
        assert!(app.animate(SECOND * 2 + 450_000_000));
        assert_ne!(plot(&mut app, Scale::ONE), middle);
        assert!(!app.animate(SECOND * 4));
        let end = plot(&mut app, Scale::ONE);
        assert_ne!(end, middle);
        append(&mut app, count * 2 + 2, Some(35.));
        app.animate(SECOND * 4);
        assert_eq!(plot(&mut app, Scale::ONE), end);
        app.animate(SECOND * 4 + 300_000_000);
        let interrupted = plot(&mut app, Scale::ONE);
        append(&mut app, count * 2 + 3, Some(60.));
        app.animate(SECOND * 4 + 300_000_000);
        assert_eq!(plot(&mut app, Scale::ONE), interrupted);
        app.paused = true;
        assert!(!app.animate(SECOND * 6));
    }
}

#[test]
fn graph_repaint_matches_full_frame_after_resize_and_popup_input() {
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let mut app = crate::tests::fixture();
    app.motion = Motion::new(120_000_000);
    append(&mut app, 0, Some(12.));
    append(&mut app, 2, Some(42.));
    app.animate(0);
    plot(&mut app, Scale::ONE);
    append(&mut app, 4, Some(75.));
    app.animate(SECOND * 2);
    for (i, units) in [120, 138, 240].into_iter().enumerate() {
        let scale = Scale::from_units(units);
        app.resize(Size::new(481 + i as u32 * 97, 383 + i as u32 * 127));
        if i == 0 {
            app.hover = Hit::Card(crate::performance::Metric::Cpu);
        } else if i == 1 {
            app.open_menu(2, 20, 32);
        } else if i == 2 {
            app.dismiss();
            app.switch(Hit::Performance);
        }
        assert!(app.animate(SECOND * 2 + (i as u64 + 1) * 160_000_000));
        let layout = app.layout;
        let mut render = |app: &mut App, area: Rect| {
            let size = area.scaled(scale);
            let mut pixels = vec![0; (size.width * size.height) as usize];
            widgets.draw(&mut pixels, area, scale, |brush| draw(brush, app, &layout));
            pixels
        };
        let full = render(&mut app, layout.bounds);
        let regions = graph_regions(&app);
        assert!(!regions[0].is_empty());
        assert_eq!(!regions[1].is_empty(), app.performance.active);
        for damage in regions.into_iter().filter(|r| !r.is_empty()) {
            let physical = damage.scaled(scale);
            let mut partial = vec![0; (physical.width * physical.height) as usize];
            graph_frame(&mut widgets, &mut partial, damage, scale, &mut app);
            let stride = layout.bounds.scaled(scale).width as usize;
            assert_eq!(physical.width as usize, stride);
            let start = stride * physical.y as usize;
            assert!(partial == full[start..start + partial.len()], "{scale:?}");
        }
    }
}

#[test]
fn card_trace_preserves_explicit_and_elapsed_gaps_and_stops_when_flat() {
    for gap in [false, true] {
        let mut app = App::new(DEFAULT_SIZE);
        let empty = plot(&mut app, Scale::ONE);
        append(&mut app, 0, Some(10.));
        append(&mut app, 2, Some(20.));
        if gap {
            append(&mut app, 4, None);
        }
        let next = if gap { 6 } else { 20 };
        append(&mut app, next, Some(30.));
        append(&mut app, next + 2, Some(40.));
        let frame = plot(&mut app, Scale::ONE);
        let width = app.layout.cards[0].inset(1).width as usize;
        assert!(
            (width / 2..frame.len())
                .step_by(width)
                .all(|i| frame[i] == empty[i])
        );
        assert_ne!(frame, empty);
    }
    let mut flat = App::new(DEFAULT_SIZE);
    flat.motion = Motion::new(120_000_000);
    for i in 0..4 {
        append(&mut flat, 2 * i, Some(20.));
        flat.animate(SECOND * 2 * i);
        plot(&mut flat, Scale::ONE);
        assert!(flat.performance.trends.iter().all(|trend| !trend.moving()));
    }
}

#[test]
fn a_measured_peak_moves_steadily_even_when_the_clock_skips_a_frame() {
    let mut app = App::new(DEFAULT_SIZE);
    app.motion = Motion::new(120_000_000);
    for i in 0..=30 {
        append(&mut app, i * 2, Some(if i == 16 { 100. } else { 5. }));
    }
    app.switch(Hit::Performance);
    app.animate(0);
    let area = app.charts().hero;
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let width = area.width as usize;
    let mut pixels = vec![0; width * area.height as usize];
    let mut peak = |app: &mut App| {
        pixels.fill(0);
        widgets.draw(&mut pixels, area, Scale::ONE, |brush| {
            performance::paint(brush, app);
        });
        // Only the single measured peak reaches the top of the plot.
        let mut positions = pixels[..width * 6]
            .iter()
            .enumerate()
            .filter(|&(_, &p)| (p >> 16 & 255) > (p & 255) + 60)
            .map(|(i, _)| i % width);
        let x = positions.next().expect("the peak must stay at full height");
        assert!(positions.all(|other| other.abs_diff(x) < 6));
        x
    };
    let start = peak(&mut app);
    append(&mut app, 62, Some(10.));
    for millis in [
        0, 100, 200, 300, 500, 600, 700, 800, 900, 1000, 1100, 1200, 1500, 1900, 2000,
    ] {
        app.animate(SECOND * 2 + millis * 1_000_000);
        let displacement = start - peak(&mut app);
        let expected = area.width as f64 / 30. * millis as f64 / 2000.;
        assert!(
            (displacement as f64 - expected).abs() <= 1.,
            "{millis} ms: moved {displacement} px instead of {expected}"
        );
    }
    assert!(!app.animate(SECOND * 4));
    assert_eq!(app.snapshot.current.cpu, Some(10.));
}

#[test]
fn refresh_jitter_leaves_a_full_flat_trace_steady_at_the_left_edge() {
    let mut app = App::new(DEFAULT_SIZE);
    app.motion = Motion::new(120_000_000);
    for i in 0..=30 {
        append(&mut app, i * 2, Some(40.));
    }
    app.switch(Hit::Performance);
    app.animate(0);
    // A one millisecond scheduling delay must not drop a visible segment
    // or make a full window of identical values start scrolling again.
    let mut snapshot = app.snapshot.clone();
    let detail = &mut snapshot.detail;
    detail.current = Arc::new(DetailPoint {
        at: Duration::from_millis(62_001),
        summary: snapshot.current,
        ..Default::default()
    });
    detail.history.push(detail.current.clone());
    app.received(snapshot);
    app.animate(SECOND * 2);
    let area = app.charts().hero;
    let mut pixels = vec![0; (area.width * area.height) as usize];
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    Widgets::new(&mut text, &theme, &mut shapes).draw(&mut pixels, area, Scale::ONE, |brush| {
        performance::paint(brush, &mut app);
    });
    assert!(pixels.chunks_exact(area.width as usize).any(|row| {
        let p = row[4];
        (p >> 16 & 255) > (p & 255) + 60
    }));
    assert!(app.performance.plot_damage.is_empty());
    assert!(graph_regions(&app).iter().all(|region| region.is_empty()));
}

#[test]
fn hover_and_last_graph_tick_repair_nonadjacent_rows() {
    use stilra_ui::interact::EASE_NS;
    let mut app = crate::tests::fixture();
    app.motion = Motion::new(EASE_NS);
    app.resize(Size::new(700, 600));
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let scale = Scale::from_units(138);
    let layout = app.layout;
    let size = layout.bounds.scaled(scale);
    let mut displayed = vec![0; (size.width * size.height) as usize];
    append(&mut app, 2, Some(0.2));
    append(&mut app, 4, Some(0.5));
    app.animate(0);
    widgets.draw(&mut displayed, layout.bounds, scale, |brush| {
        draw(brush, &mut app, &layout)
    });
    append(&mut app, 6, Some(0.1));
    let mut rows = Rect::default();
    for (tick, hover) in [
        (1, Hit::None),
        (1_900_000_000, Hit::Row(0)),
        (1_950_000_000, Hit::Row(4)),
        (2_000_000_001, Hit::None),
        (2_500_000_000, Hit::None),
    ] {
        rows = rows.union(crate::runtime::hover_rows(&layout, app.hover, hover));
        app.hover = hover;
        app.animate(tick);
        let plot = graph_regions(&app)[0];
        let mut current = vec![0; displayed.len()];
        assert!(
            widgets
                .draw(&mut current, layout.bounds, scale, |brush| draw(
                    brush, &mut app, &layout
                ))
                .is_empty()
        );
        if tick == 1 {
            displayed = current;
            continue;
        }
        let damage =
            crate::runtime::hover_damage(layout.bounds, rows, Rect::default(), Rect::default());
        rows = app.motion.row_fades;
        if tick == 2_000_000_001 {
            assert!(!plot.is_empty());
        }
        for area in [damage, plot] {
            let r = area.scaled(scale);
            for y in r.y..r.bottom() {
                let start = (y * size.width + r.x) as usize;
                let range = start..start + r.width as usize;
                displayed[range.clone()].copy_from_slice(&current[range]);
            }
        }
        assert!(displayed == current, "stale pixels at {tick}");
    }
}
