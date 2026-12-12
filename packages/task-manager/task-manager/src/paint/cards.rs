use stilra_ui::{Brush, IconKind, Rect, Rgba, Theme};

use super::{BODY, SMALL, UNAVAILABLE, alpha, inset, memory, readings::reading, symbol};
use crate::{App, Hit, performance::Metric};

impl Metric {
    pub(super) fn style(self, theme: &Theme) -> (&'static str, IconKind, Rgba) {
        let dark = theme.prefers_dark();
        match self {
            Self::Gpu => (
                "GPU",
                IconKind::Monitor,
                if dark {
                    Rgba::opaque(243, 143, 170)
                } else {
                    Rgba::opaque(164, 39, 85)
                },
            ),
            Self::Cpu => ("CPU", IconKind::Processor, theme.accent_text),
            Self::Memory => (
                "Memory",
                IconKind::Memory,
                if dark {
                    Rgba::opaque(180, 154, 250)
                } else {
                    Rgba::opaque(106, 65, 172)
                },
            ),
            Self::Disk => (
                "Disk",
                IconKind::Drive,
                if dark {
                    Rgba::opaque(117, 200, 255)
                } else {
                    Rgba::opaque(24, 105, 163)
                },
            ),
            Self::Network => (
                "Network",
                IconKind::Ethernet,
                if dark {
                    Rgba::opaque(100, 216, 188)
                } else {
                    Rgba::opaque(14, 109, 87)
                },
            ),
        }
    }
}

pub(super) fn paint(brush: &mut Brush, app: &mut App, cards: [Rect; 5]) {
    let snapshot = &app.snapshot;

    let mut chart = std::mem::take(&mut app.performance.line);
    let metrics = Metric::ALL;
    for (area, metric) in cards.into_iter().zip(metrics) {
        if area.is_empty() || !area.intersects(brush.painter.clip()) {
            continue;
        }
        let theme = brush.theme;
        let (label, glyph, color) = metric.style(theme);
        let (pad, top, size, height) = match area.height {
            ..68 => (6, 3, 14, 18),
            68..80 => (6, 4, 16, 22),
            80..112 => (12, 12, 22, 38),
            _ => (16, 14, 26, 48),
        };
        let active = app.performance.active && app.performance.metric == metric;
        let amount = app.motion.selection(Hit::Card(metric), active);
        brush.frame(
            area,
            12,
            alpha(theme.card, 9).lerp(alpha(color, 22), amount),
            Some(theme.separator.lerp(alpha(color, 146), amount)),
        );

        let state = super::state(app, Hit::Card(metric));
        brush.tint(area, 12, theme.hover, super::tint(app, Hit::Card(metric)));
        if state.focus {
            brush.focus_ring(area, 12);
        }
        let content = inset(area, pad, pad);
        let heading = Rect::new(content.x, area.y + top, content.width, 18);
        let title = if size < 20 { SMALL } else { BODY };
        let text = if heading.width >= 86 {
            symbol(brush, glyph, heading.place(18, 18, 0., 0.5), 18, color);
            inset(heading, 24, 0)
        } else {
            heading
        };
        brush.label_left(label, title, text, theme.text2.lerp(color, amount));
        let emphasis = if state.focus {
            1.
        } else {
            (super::tint(app, Hit::Card(metric)) / 0.65).min(1.)
        };
        let ink = theme.text3.lerp(color, emphasis.max(amount));
        if heading.width >= 100 {
            symbol(
                brush,
                if active {
                    IconKind::ChevronDown
                } else {
                    IconKind::ChevronRight
                },
                heading.place(14, 14, 1., 0.5),
                14,
                ink,
            );
        }
        let needed =
            brush.text.measure(label, title) + brush.text.measure("View graph", SMALL) + 56;
        if !active && heading.width >= needed && emphasis > 0. {
            brush.label_right(
                "View graph",
                SMALL,
                inset(heading, 0, 18),
                alpha(color, (255. * emphasis) as u8),
            );
        }
        let plot = area.inset(1).place(area.width - 2, height, 0., 1.);
        let line = Rect::from_edges(content.x, heading.bottom(), content.right(), plot.y);
        let value = if metric == Metric::Gpu {
            let gpu = app.performance.gpu(&snapshot.detail);
            let used = gpu
                .filter(|_| line.width >= 126)
                .and_then(|g| g.vram_used)
                .map_or_else(String::new, |n| format!("{} VRAM", memory(n)));
            let utilization = gpu
                .and_then(|g| g.utilization)
                .map_or_else(|| UNAVAILABLE.into(), |v| format!("{v:.0}%"));
            (utilization, used)
        } else {
            let (value, unit) = metric.reading(snapshot.current);
            if metric == Metric::Memory && line.width < 100 && !unit.is_empty() {
                (value, "GB".to_owned())
            } else {
                (value, unit)
            }
        };
        reading(brush, line, value, size);
        trend(brush, app, metric, plot, color, &mut chart);
    }
    app.performance.line = chart;
}

fn trend(
    brush: &mut Brush,
    app: &App,
    metric: Metric,
    plot: Rect,
    color: Rgba,
    chart: &mut stilra_ui::widgets::Sparkline,
) {
    let snapshot = &app.snapshot;
    let selected = app.performance.gpu(&snapshot.detail);
    let history = &snapshot.detail.history;
    let start = history.len().saturating_sub(snapshot.history.len());
    let values = snapshot
        .history
        .iter()
        .enumerate()
        .map(|(index, &summary)| {
            if metric == Metric::Gpu {
                let id = &selected?.id;
                history
                    .get(start + index)?
                    .gpus
                    .iter()
                    .find(|gpu| &gpu.id == id)?
                    .utilization
            } else {
                metric.sample(summary)
            }
        });
    let mut high = values.clone().flatten().fold(1., f64::max);
    let low = if matches!(metric, Metric::Memory) {
        // Reserve headroom around the much smaller variations in RAM usage.
        high += 0.25;
        (values.clone().flatten().fold(high, f64::min) - 0.65).max(0.)
    } else {
        0.
    };
    let samples = values.map(|value| value.map(|sample| (sample - low) / (high - low)));

    let n = samples.len();
    let phase = app.motion.sample();
    if phase < 1. && n >= 2 {
        let mut last = None;
        let points = samples.enumerate().map(|(i, value)| {
            let previous = last.replace(value);
            let mut y = value?;
            if i + 1 == n
                && let Some(Some(from)) = previous
            {
                y = from + (y - from) * phase;
            }
            let x = (i as f64 + 1. - phase) / (n - 1) as f64;
            Some((x.min(1.), 0.05 + 0.87 * y.clamp(0., 1.)))
        });
        chart.paint_points(brush, plot, color, points);
    } else {
        chart.paint(brush, plot, color, samples);
    }
}
