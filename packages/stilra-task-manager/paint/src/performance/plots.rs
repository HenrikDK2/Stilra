mod labels;
mod sweep;
use super::*;
use crate::metrics::DetailPoint;
use labels::ink;
use std::sync::Arc;
use stilra_ui::widgets::Sparkline;
use task_views::performance::series::{Axis, Series};

struct Timeline<'a> {
    viewport: Rect,
    history: &'a [Arc<DetailPoint>],
    moving: Rect,
    opacity: u8,
    progress: f64,
    interval: f64,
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
            moving: Rect::default(),
            opacity,
            progress,
            interval,
            app,
            cursor,
            seconds: view.seconds(),
            line,
        }
    }

    fn write_reading(&self, series: &Series, out: &mut crate::format::StackBuf<64>) {
        let last = series.samples.len().saturating_sub(1);
        series.write_reading(
            series
                .samples
                .get(self.cursor.unwrap_or(last))
                .copied()
                .flatten(),
            out,
        );
    }

    // A flat line filling the time window looks the same after scrolling.
    // Skip initial missing readings, but allow real gaps to move.
    fn moves(&self, series: &Series) -> bool {
        let Some((_, past)) = series.samples.split_last() else {
            return false;
        };
        if self.progress == 1. {
            return false;
        }
        let Some(first) = past.iter().position(Option::is_some) else {
            return false;
        };
        series.samples[first..]
            .iter()
            .any(|&value| value != past[first])
            || self.history[first..]
                .windows(2)
                .any(|p| p[1].at.saturating_sub(p[0].at).as_secs_f64() > 4.)
    }

    fn draw(&mut self, brush: &mut Brush, area: Rect, color: Rgba, series: &Series, main: bool) {
        if !area.intersects(brush.painter.clip()) {
            return;
        }
        if self.moves(series) {
            self.moving = self.moving.union(area.intersection(self.viewport));
        }
        let theme = brush.theme;
        let height = area.height - 4;
        let steps = if main { 4 } else { 2 };
        let mut tick_buf = crate::format::StackBuf::<64>::new();
        for i in 0..=steps {
            let y = area.y + 2 + i * height / steps;
            brush.separator(Rect::new(area.x, y, area.width, 1));
            if main && i % 2 == 0 {
                tick_buf.clear();
                series.write_format(Some(series.max * (1. - f64::from(i) / 4.)), &mut tick_buf);
                let label = Rect::new(area.right(), y - 12, 72, 24);
                brush.label_right(
                    &tick_buf,
                    SMALL,
                    label,
                    ink(self.viewport, label, theme.text2),
                );
            }
            if main {
                let x = area.x + i * (area.width - 1) / steps;
                brush.separator(Rect::new(x, area.y + 2, 1, height));
            }
        }
        let history = self.history;
        let axis = series.axis(self.seconds, self.interval);
        let end = self.app.snapshot.detail.current.at;
        let progress = self.progress;
        let x_at = |i: usize| axis.x(end.saturating_sub(history[i].at), progress);
        // Limit interpolation to adjacent refreshes. A pause should leave
        // blank space on a true time axis, even across a manual refresh.
        let position = |i: usize, v: f64| {
            (
                x_at(i),
                (2. + (v / series.max).clamp(0., 1.) * f64::from(height)) / f64::from(area.height),
            )
        };
        self.trace(brush, area, color, series, axis);
        if axis.span > 0.
            && let Some((i, &Some(value))) = series.samples.iter().enumerate().next_back()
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
        if let Some(i) = self.cursor.filter(|&i| x_at(i) >= 0.) {
            let x = area.x + (x_at(i) * f64::from(area.width - 1)).round() as i32;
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
            self.time_labels(brush, area, true, axis.span);
        }
    }
}

fn section_palette(metric: Metric, color: Rgba, theme: &stilra_ui::Theme) -> [Rgba; 3] {
    let second = if metric == Metric::Disk {
        Metric::Memory
    } else {
        Metric::Disk
    };

    let third = if metric == Metric::Network {
        Metric::Memory
    } else {
        Metric::Network
    };
    [
        color,
        cards::metric_style(second, theme).2,
        cards::metric_style(third, theme).2,
    ]
}

pub(super) fn paint(
    brush: &mut Brush,
    app: &App,
    charts: &Charts,
    data: &Dashboard,
    line: &mut Sparkline,
) -> Rect {
    let theme = brush.theme;
    let clip = brush.painter.clip();
    let damage = charts.viewport.intersection(clip);
    brush.painter.set_clip(damage);
    let metric = app.performance.metric;
    let color = cards::metric_style(metric, theme).2;
    let mut time = Timeline::new(app, line, charts.viewport);
    let heading = charts.hero_title;
    brush.label_left(
        &data.main.title,
        Style::new(16, 400),
        heading,
        ink(charts.viewport, heading, theme.text1),
    );
    let mut hero_reading = crate::format::StackBuf::<64>::new();
    time.write_reading(&data.main, &mut hero_reading);
    let hero_ink = ink(charts.viewport, heading, color);
    brush.label_right(&hero_reading, Style::new(18, 400), heading, hero_ink);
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
    let palette = section_palette(metric, color, theme);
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
    time.moving
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod startup;

#[cfg(test)]
mod rolling;
