mod labels;
use super::*;
use crate::{metrics::DetailPoint, performance::series::Series};
use labels::ink;
use std::sync::Arc;
use stilra_ui::widgets::Sparkline;

struct Timeline<'a> {
    viewport: Rect,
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
    fn new(app: &'a App, line: &'a mut Sparkline, viewport: Rect) -> Self {
        let view = &app.performance;
        let detail = &app.snapshot.detail;
        let history = view.plot_history(detail);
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
            viewport,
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
                let label = Rect::new(area.right(), y - 12, 72, 24);
                brush.label_right(&value, SMALL, label, ink(self.viewport, label, theme.text2));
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
                (2. + (v / series.max).clamp(0., 1.) * f64::from(height)) / f64::from(area.height),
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
        if !series
            .samples
            .iter()
            .enumerate()
            .any(|(i, v)| x_at(i) >= 0. && v.is_some())
        {
            let label = if history.len() < 2 {
                "Collecting samples…"
            } else {
                "Unavailable"
            };
            brush.caption(label, SMALL, area, ink(self.viewport, area, theme.text2));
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
    let damage = charts.viewport.intersection(clip);
    brush.painter.set_clip(damage);
    let metric = app.performance.metric;
    let color = metric.style(theme).2;
    let mut time = Timeline::new(app, line, charts.viewport);
    let heading = charts.hero_title;
    brush.label_left(
        &data.main.title,
        Style::new(16, 400),
        heading,
        ink(charts.viewport, heading, theme.text1),
    );
    brush.label_right(
        &time.reading(&data.main),
        Style::new(18, 400),
        heading,
        ink(charts.viewport, heading, color),
    );
    time.draw(brush, charts.hero, color, &data.main, true);
    for ((name, value), area) in data.facts.iter().zip(charts.facts) {
        let row = Rect { height: 24, ..area };
        let reading = row.offset(0, 28);
        brush.label_left(name, BODY, row, ink(charts.viewport, row, theme.text2));
        brush.label_left(
            value,
            Style::new(18, 400),
            reading,
            ink(charts.viewport, reading, theme.text1),
        );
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
    for (index, section) in charts.sections.iter().enumerate() {
        if !section.area.intersects(damage) {
            continue;
        }
        // A second rule directly beneath the processor grid reads as
        // another tick below zero. Let the following heading divide them.
        if index == 0 || charts.sections[index - 1].axis_width == 0 {
            brush.separator(Rect {
                height: 1,
                ..section.area
            });
        }
        let title = section.heading(charts.viewport);
        let mut band = charts.viewport;
        band.height = band.height.min(section.cell(0).y - band.y);
        brush.label_left(
            section.title,
            Style::new(16, 400),
            title,
            ink(band, title, theme.text1),
        );
        // Include the row's label margins, which extend beyond its plot.
        // Narrow repaints can touch only the scale to the right of a cell.
        let first = section.cell(0).y;
        let row = ((damage.y - first).max(0) / section.height) as usize;
        for i in row * section.columns..section.count {
            let cell = section.cell(i);
            if cell.y >= damage.bottom() {
                break;
            }
            if section.axis_width > 0 {
                let last = (i + 1).is_multiple_of(section.columns) || i + 1 == section.count;
                time.processor_scale(
                    brush,
                    Charts::plot(cell),
                    if last { section.axis_width } else { 0 },
                );
            }
            if !cell.intersects(damage) {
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

#[cfg(test)]
mod tests;
