use super::*;
use crate::{metrics::DetailPoint, performance::series::Series};
use std::sync::Arc;
use stilra_ui::widgets::Sparkline;

struct Timeline<'a> {
    history: &'a [Arc<DetailPoint>],
    opacity: u8,
    progress: f64,
    shift: f64,
    app: &'a App,
    cursor: Option<usize>,
    seconds: u64,
    line: &'a mut Sparkline,
}

impl<'a> Timeline<'a> {
    fn new(app: &'a App, line: &'a mut Sparkline) -> Self {
        let view = &app.performance;
        let detail = &app.snapshot.detail;
        let history = view.history(detail);
        let interval = match history {
            [.., previous, last] => last.at.saturating_sub(previous.at).as_secs_f64(),
            _ => 0.,
        };
        let progress = if interval > 4. || view.inspected.is_some() {
            1.
        } else {
            app.motion.sample()
        };
        let shift = (1. - progress) * interval / view.seconds() as f64;
        let cursor = history.iter().position(|p| Some(p.at) == view.inspected);
        let card = app.motion.selection(Hit::Card(view.metric), true);
        let range = app.motion.selection(Hit::TimeRange(view.range), true);
        let opacity = if cursor.is_some() {
            255
        } else {
            (127. + 128. * card.min(range)) as u8
        };
        Self {
            history,
            opacity,
            progress,
            shift,
            app,
            cursor,
            seconds: view.seconds(),
            line,
        }
    }

    fn reading(&self, series: &Series) -> String {
        let last = series.samples.len().saturating_sub(1);
        series.reading(
            series
                .samples
                .get(self.cursor.unwrap_or(last))
                .copied()
                .flatten(),
        )
    }

    fn draw(&mut self, brush: &mut Brush, area: Rect, color: Rgba, series: &Series, main: bool) {
        if !area.intersects(brush.painter.clip()) {
            return;
        }
        let theme = brush.theme;
        let height = area.height - 4;
        let steps = if main { 4 } else { 2 };
        for i in 0..=steps {
            let y = area.y + 2 + i * height / steps;
            brush.separator(Rect::new(area.x, y, area.width, 1));
            if main && i % 2 == 0 {
                let value = series.format(Some(series.max * (1. - f64::from(i) / 4.)));
                brush.label_right(
                    &value,
                    SMALL,
                    Rect::new(area.right(), y - 12, 72, 24),
                    theme.text2,
                );
            }
            if main {
                let x = area.x + i * (area.width - 1) / steps;
                brush.separator(Rect::new(x, area.y + 2, 1, height));
            }
        }
        let history = self.history;
        let progress = self.progress;
        let shift = self.shift;
        let app = self.app;
        let x_at = |i: usize| {
            (app.performance
                .fraction(&app.snapshot.detail, history[i].at)
                + shift)
                .min(1.)
        };
        // Limit interpolation to adjacent refreshes. A pause should leave
        // blank space on a true time axis, even across a manual refresh.
        let position = |i: usize, v: f64| {
            (
                x_at(i),
                (2. + v / series.max * f64::from(height)) / f64::from(area.height),
            )
        };
        let points = series.samples.iter().enumerate().flat_map(|(i, &v)| {
            let gap = i > 0
                && history[i]
                    .at
                    .saturating_sub(history[i - 1].at)
                    .as_secs_f64()
                    > 4.;
            let v = if i + 1 == history.len() && i > 0 && progress < 1. {
                v.map(|value| {
                    series.samples[i - 1].map_or(value, |old| old + (value - old) * progress)
                })
            } else {
                v
            };
            gap.then_some(None)
                .into_iter()
                .chain(std::iter::once(v.map(|n| position(i, n))))
        });
        self.line
            .paint_points(brush, area, alpha(color, self.opacity), points);
        if let Some((i, &Some(value))) = series.samples.iter().enumerate().next_back()
            && (i == 0
                || series.samples[i - 1].is_none()
                || history[i]
                    .at
                    .saturating_sub(history[i - 1].at)
                    .as_secs_f64()
                    > 4.)
        {
            let y = area.bottom() - (position(i, value).1 * f64::from(area.height)).round() as i32;
            brush.frame(Rect::new(area.right() - 5, y - 3, 6, 6), 3, color, None);
        }
        if !series.samples.iter().any(Option::is_some) {
            let label = if history.len() < 2 {
                "Collecting samples…"
            } else {
                "Unavailable"
            };
            brush.caption(label, SMALL, area, theme.text2);
        }
        if let Some(i) = self.cursor {
            let x = area.x + (x_at(i) * f64::from(area.width)).round() as i32;
            brush.frame(
                Rect::new(x, area.y, 1, area.height),
                0,
                alpha(theme.text1, 164),
                None,
            );
            if let Some(v) = series.samples[i] {
                let y = area.bottom() - (position(i, v).1 * f64::from(area.height)).round() as i32;
                brush.frame(Rect::new(x - 4, y - 4, 8, 8), 4, color, Some(theme.popover));
            }
        }
        if main {
            self.time_labels(brush, area, true);
        }
    }

    fn time_labels(&self, brush: &mut Brush, area: Rect, main: bool) {
        let theme = brush.theme;
        let labels = Rect::new(area.x, area.bottom() + 12, area.width, 24);
        brush.label_left(&ago(self.seconds), SMALL, labels, theme.text2);
        brush.label_right("Now", SMALL, labels, theme.text2);
        if main {
            for i in 1..4 {
                if i != 2 && area.width < 480 {
                    continue;
                }
                let tick = Rect::new(
                    labels.x + labels.width * i / 4 - 48,
                    labels.y,
                    96,
                    labels.height,
                );
                brush.caption(
                    &ago(self.seconds * (4 - i as u64) / 4),
                    SMALL,
                    tick,
                    theme.text2,
                );
            }
        }
    }

    fn small(
        &mut self,
        brush: &mut Brush,
        cell: Rect,
        color: Rgba,
        series: &Series,
        timeline: bool,
    ) {
        let theme = brush.theme;
        let title = Rect { height: 28, ..cell };
        let reading = self.reading(series);
        let width = brush.text.measure(&reading, Style::new(14, 400)) + 12;
        let name = brush.text.measure(&series.title, BODY);
        if name + width > title.width {
            brush.label_left(&series.title, SMALL, title.offset(0, -8), theme.text2);
            brush.label_right(&reading, SMALL, title.offset(0, 10), theme.text1);
        } else {
            brush.label_left(&series.title, BODY, title, theme.text2);
            brush.label_right(&reading, Style::new(14, 400), title, theme.text1);
        }
        let area = Charts::plot(cell);
        self.draw(brush, area, color, series, false);
        if timeline {
            self.time_labels(brush, area, false);
        }
    }
}

fn ago(seconds: u64) -> String {
    if seconds == 60 {
        return "60 s ago".into();
    }
    match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s} s ago"),
        (m, 0) => format!("{m} min ago"),
        (m, s) => format!("{m}m {s}s ago"),
    }
}

pub(super) fn paint(
    brush: &mut Brush,
    app: &App,
    charts: &Charts,
    data: &Dashboard,
    line: &mut Sparkline,
) {
    let theme = brush.theme;
    let clip = brush.painter.clip();
    brush.painter.set_clip(charts.viewport.intersection(clip));
    let metric = app.performance.metric;
    let color = metric.style(theme).2;
    let mut time = Timeline::new(app, line);
    let heading = Rect {
        y: charts.hero.y - 68,
        height: 40,
        ..charts.viewport
    };
    brush.label_left(&data.main.title, Style::new(16, 400), heading, theme.text1);
    brush.label_right(
        &time.reading(&data.main),
        Style::new(18, 400),
        heading,
        color,
    );
    time.draw(brush, charts.hero, color, &data.main, true);
    for ((name, value), area) in data.facts.iter().zip(charts.facts) {
        let row = Rect { height: 24, ..area };
        brush.label_left(name, BODY, row, theme.text2);
        brush.label_left(value, Style::new(18, 400), row.offset(0, 28), theme.text1);
    }
    let series = data.graphs.iter().chain(&data.extra).chain(&data.sensors);
    let palette = [
        color,
        if metric == Metric::Disk {
            Metric::Memory
        } else {
            Metric::Disk
        }
        .style(theme)
        .2,
        if metric == Metric::Network {
            Metric::Memory
        } else {
            Metric::Network
        }
        .style(theme)
        .2,
    ];
    for section in &charts.sections {
        if !section.area.intersects(brush.painter.clip()) {
            continue;
        }
        brush.separator(Rect {
            height: 1,
            ..section.area
        });
        let title = Rect {
            height: 80,
            ..section.area
        };
        brush.label_left(section.title, Style::new(16, 400), title, theme.text1);
        for i in 0..section.count {
            let cell = section.cell(i);
            if !cell.intersects(brush.painter.clip()) {
                continue;
            }
            let tint = if section.timeline {
                palette[i % 3]
            } else {
                color
            };
            if let Some(trace) = series.clone().nth(section.first + i) {
                time.small(brush, cell, tint, trace, section.timeline);
            }
        }
    }
    brush.painter.set_clip(clip);
}
