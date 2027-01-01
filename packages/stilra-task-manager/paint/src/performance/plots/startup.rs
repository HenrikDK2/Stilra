#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::{
    Size,
    metrics::{Point, gpu::GpuSample},
    motion::Motion,
};
use std::time::Duration;
use stilra_ui::{Scale, Shapes, Theme, Widgets};

fn readings(count: u64) -> App {
    let mut app = App::new(Size::new(1360, 1300));
    let mut snapshot = app.snapshot.clone();
    for i in 0..=count {
        let v = (i != 0).then_some([18., 50., 42., 33., 45., 33.][i as usize % 6]);
        let summary = Point {
            cpu: v,
            memory_used: v.map(|value| 5_000_000_000 + value as u64 * 8_000_000),
            memory_total: Some(16_000_000_000),
            disk: v.map(|value| value * 10_000.),
            network: v.map(|value| value * 7000.),
        };
        let point = Arc::new(DetailPoint {
            at: Duration::from_secs(100 + i * 2),
            summary,
            cores: vec![(0, v)],
            memory_cached: v.map(|value| value as u64 * 40_000_000),
            memory_pressure: v.map(|_| 0.),
            swap_total: Some(4_000_000_000),
            swap_used: v.map(|_| 0),
            disk_read: v,
            network_receive: v,
            gpus: vec![GpuSample {
                utilization: v,
                engines: vec![("Render".into(), v)],
                ..Default::default()
            }],
            ..Default::default()
        });
        snapshot.current = summary;
        snapshot.history.push(summary);
        snapshot.detail.history.push(point.clone());
        snapshot.detail.current = point;
    }
    app.received(snapshot);
    app.switch(Hit::Card(Metric::Memory));
    app
}

fn assert_filled(app: &App, count: u64, progress: f64) {
    let data = app.performance.dashboard.as_ref().unwrap();
    let mut text = Text::hermetic();
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let mut line = Sparkline::default();
    let area = Rect::new(0, 0, 400, 100);
    let mut time = Timeline::new(app, &mut line, area);
    time.progress = progress;
    let mut pixels = vec![0; 400 * 100];
    let plots = std::iter::once(&data.main)
        .chain(&data.graphs)
        .chain(&data.extra);
    for series in plots.filter(|s| s.samples.iter().any(Option::is_some)) {
        pixels.fill(0);
        widgets.draw(&mut pixels, area, Scale::ONE, |brush| {
            time.draw(brush, area, theme.accent, series, false);
        });
        for x in [2, 80, 200, 320, 397] {
            let ink = pixels.as_chunks::<400>().0.iter().any(|row| {
                let p = row[x];
                (p >> 16 & 255).abs_diff(p & 255) > 60
            });
            assert!(
                ink,
                "{} at x={x}, {count} readings, {progress}",
                series.title
            );
        }
    }
}

#[test]
fn first_two_and_six_readings_span_every_resource_at_every_zoom() {
    for count in [1, 2, 6] {
        let mut app = readings(count);
        for metric in Metric::ALL {
            app.switch(Hit::Card(metric));
            for range in 0..3 {
                app.switch(Hit::TimeRange(range));
                for progress in [1., 0., 0.5] {
                    assert_filled(&app, count, progress);
                }
            }
        }
        assert_eq!(app.snapshot.detail.history.len(), count as usize + 1);
    }
}

#[test]
fn startup_hover_uses_the_measured_span_even_when_paused() {
    let mut app = readings(6);
    app.motion = Motion::new(120_000_000);
    app.paused = true;
    for range in [0, 2, 1, 0] {
        app.switch(Hit::TimeRange(range));
        let charts = app.charts();
        for area in [charts.hero, Charts::plot(charts.sections[0].cell(0))] {
            for i in 0..6 {
                app.pointer = Some((area.x + (area.width - 1) * i / 5, area.center().1));
                app.inspect_graph();
                let at = Duration::from_secs(102 + i as u64 * 2);
                assert_eq!(app.performance.inspected, Some(at));
            }
        }
    }
}

#[test]
fn sensors_start_independently_and_keep_missing_intervals() {
    let mut app = readings(6);
    let mut snapshot = app.snapshot.clone();
    for i in [1, 2, 4] {
        Arc::make_mut(&mut snapshot.detail.history[i]).memory_pressure = None;
    }
    app.received(snapshot);
    let data = app.performance.dashboard.as_ref().unwrap();
    let mut line = Sparkline::default();
    let charts = app.charts();
    let mut time = Timeline::new(&app, &mut line, charts.viewport);
    time.progress = 0.5;
    let pressure = &data.graphs[0];
    assert!(time.moves(pressure));
    assert!(!time.moves(&data.graphs[1]));
    assert_eq!(pressure.axis(60, 2.).span, 6.);
    assert_eq!(data.main.axis(60, 2.).span, 10.);

    let area = Charts::plot(charts.sections[0].cell(0));
    let mut text = Text::hermetic();
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut pixels = vec![0; (area.width * area.height) as usize];
    Widgets::new(&mut text, &theme, &mut shapes).draw(&mut pixels, area, Scale::ONE, |brush| {
        time.draw(brush, area, theme.accent, pressure, false);
    });
    let has_line = |x: usize| {
        pixels.chunks_exact(area.width as usize).any(|row| {
            let p = row[x];
            (p >> 16 & 255).abs_diff(p & 255) > 60
        })
    };
    assert!(!has_line(area.width as usize / 3));
    assert!(has_line(area.width as usize - 4));
    for (area, at) in [(area, 106), (charts.hero, 102)] {
        app.pointer = Some((area.x, area.center().1));
        app.inspect_graph();
        assert_eq!(app.performance.inspected, Some(Duration::from_secs(at)));
    }
}

#[test]
fn growing_axis_reaches_the_window_limit_without_an_empty_leading_edge() {
    for millis in [999, 1000, 1001] {
        let mut app = readings(31);
        let mut snapshot = app.snapshot.clone();
        let latest = Arc::make_mut(snapshot.detail.history.last_mut().unwrap());
        latest.at = Duration::from_millis(161_000 + millis);
        snapshot.detail.current = snapshot.detail.history.last().unwrap().clone();
        app.received(snapshot);
        let series = &app.performance.dashboard.as_ref().unwrap().main;
        let age = Duration::from_millis(59_000 + millis);
        let axis = series.axis(60, 1. + millis as f64 / 1000.);
        assert!(!axis.scrolling());
        for progress in [0., 0.5, 1.] {
            assert!(axis.x(age, progress) <= 1e-12);
            assert_eq!(axis.x(Duration::ZERO, progress), 1.);
            assert_filled(&app, 31, progress);
        }
        let wide = series.axis(300, 1. + millis as f64 / 1000.);
        assert_eq!(wide.x(age, 0.5), 0.);
    }
}
