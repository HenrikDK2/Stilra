#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::{Size, metrics::Point, motion::Motion};
use std::time::Duration;
use stilra_ui::{Scale, Shapes, Theme, Widgets};

fn record(app: &mut App, millis: u64) {
    let mut snapshot = app.snapshot.clone();
    let at = Duration::from_millis(millis + 200_000);
    let load = Some(25. + (millis / 2000 % 4) as f64 * 2.);
    snapshot.current = Point {
        cpu: load,
        ..Default::default()
    };
    let detail = &mut snapshot.detail;
    detail.current = Arc::new(DetailPoint {
        at,
        summary: snapshot.current,
        cores: vec![(0, load)],
        ..Default::default()
    });
    detail.history.push(detail.current.clone());
    detail
        .history
        .retain(|p| at.saturating_sub(p.at) <= Duration::from_secs(900));
    snapshot.history = detail
        .history
        .iter()
        .filter(|p| at.saturating_sub(p.at) <= Duration::from_secs(60))
        .map(|p| p.summary)
        .collect();
    app.received(snapshot);
}

struct Sweep<'a> {
    widgets: Widgets<'a>,
    line: Sparkline,
    pixels: Vec<u32>,
}

impl Sweep<'_> {
    fn card(&mut self, app: &mut App) -> usize {
        let areas = app.layout.cards;
        let area = cards::plot(areas[0]);
        self.pixels.resize((area.width * area.height) as usize, 0);
        self.pixels.fill(0);
        self.widgets
            .draw(&mut self.pixels, area, Scale::ONE, |brush| {
                cards::paint(brush, app, areas);
            });
        self.first_pixel(area.width as usize)
    }

    fn left(&mut self, app: &App, width: i32, core: bool) -> usize {
        let area = Rect::new(0, 0, width, 80);
        let data = app.performance.dashboard.as_ref().unwrap();
        let series = if core { &data.extra[0] } else { &data.main };
        let mut time = Timeline::new(app, &mut self.line, area);
        self.pixels.resize((width * area.height) as usize, 0);
        self.pixels.fill(0);
        self.widgets
            .draw(&mut self.pixels, area, Scale::ONE, |brush| {
                time.draw(brush, area, brush.theme.accent, series, false);
            });
        self.first_pixel(width as usize)
    }

    fn first_pixel(&self, width: usize) -> usize {
        (0..width)
            .find(|&x| {
                self.pixels.chunks_exact(width).any(|row| {
                    let p = row[x];
                    (p >> 16 & 255) > (p & 255) + 60
                })
            })
            .expect("CPU trace")
    }
}

fn check(range: usize, elapsed: u64, gap: bool) {
    let mut text = Text::hermetic();
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut sweep = Sweep {
        widgets: Widgets::new(&mut text, &theme, &mut shapes),
        line: Sparkline::default(),
        pixels: Vec::new(),
    };
    let mut app = App::new(Size::new(1120, 776));
    app.motion = Motion::new(120_000_000);
    for millis in (0..=elapsed).step_by(2000) {
        if !gap || !matches!(millis, 2000 | 4000) {
            record(&mut app, millis);
        }
    }
    app.switch(Hit::Performance);
    app.switch(Hit::TimeRange(range));
    app.animate(0);
    sweep.card(&mut app);
    for extra in [2001, 3960, 6003] {
        record(&mut app, elapsed + extra);
        let now = (elapsed + extra) * 1_000_000;
        let mut frames = Vec::new();
        for offset in [0, 100, 300, 555, 1000, 1473, 1950] {
            app.animate(now + offset * 1_000_000);
            // The first size uses the cached mask on a full window.
            // A resize within the same sample uses direct rasterization.
            frames.push([
                sweep.left(&app, 1000, false),
                sweep.left(&app, 1030, false),
                sweep.left(&app, 258, true),
                sweep.left(&app, 281, true),
                sweep.card(&mut app),
            ]);
        }
        if gap {
            assert!(frames.iter().all(|row| row[0] >= 60 && row[1] >= 60));
            break;
        }
        assert!(
            frames.iter().flatten().all(|&x| x == 0),
            "blank pixels at {elapsed}+{extra} ms, columns [main, resized, core, resized core, card]: {frames:?}"
        );
    }
}

#[test]
fn rolling_minute_keeps_the_outgoing_segment_until_it_leaves() {
    check(0, 60_000, false);
}

#[test]
fn growing_and_crossing_windows_keep_the_left_edge_covered() {
    check(0, 2000, false);
    check(0, 58_000, false);
}

#[test]
fn rolling_five_minutes_keeps_the_outgoing_segment() {
    check(1, 300_000, false);
}

#[test]
fn rolling_fifteen_minutes_fills_through_the_retention_limit() {
    check(2, 900_000, false);
}

#[test]
fn an_actual_six_second_gap_scrolls_off_the_left_unfilled() {
    check(0, 60_000, true);
}
