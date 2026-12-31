use stilra_ui::{Brush, IconKind, Rect, Rgba, Theme};

use super::{BODY, SMALL, UNAVAILABLE, alpha, inset, readings::reading, symbol};
use crate::{App, Hit};
use task_views::performance::Metric;

pub(super) fn metric_style(metric: Metric, theme: &Theme) -> (&'static str, IconKind, Rgba) {
    let dark = theme.prefers_dark();
    match metric {
        Metric::Gpu => (
            "GPU",
            IconKind::Monitor,
            if dark {
                Rgba::opaque(243, 143, 170)
            } else {
                Rgba::opaque(164, 39, 85)
            },
        ),
        Metric::Cpu => ("CPU", IconKind::Processor, theme.accent_text),
        Metric::Memory => (
            "Memory",
            IconKind::Memory,
            if dark {
                Rgba::opaque(180, 154, 250)
            } else {
                Rgba::opaque(106, 65, 172)
            },
        ),
        Metric::Disk => (
            "Disk",
            IconKind::Drive,
            if dark {
                Rgba::opaque(117, 200, 255)
            } else {
                Rgba::opaque(24, 105, 163)
            },
        ),
        Metric::Network => (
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

pub(super) fn plot(area: Rect) -> Rect {
    let height = match area.height {
        ..68 => 18,
        68..80 => 22,
        80..112 => 38,
        _ => 48,
    };
    area.inset(1).place(area.width - 2, height, 0., 1.)
}

pub(super) fn paint(brush: &mut Brush, app: &mut App, cards: [Rect; 5]) {
    let mut chart = std::mem::take(&mut app.performance.line);
    let metrics = Metric::ALL;
    for (area, metric) in cards.into_iter().zip(metrics) {
        if area.is_empty() || !area.intersects(brush.painter.clip()) {
            continue;
        }
        let theme = brush.theme;
        let (label, glyph, color) = metric_style(metric, theme);
        let (pad, top, size) = match area.height {
            ..68 => (6, 3, 14),
            68..80 => (6, 4, 16),
            80..112 => (12, 12, 22),
            _ => (16, 14, 26),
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
        let plot = plot(area);
        if brush.painter.clip().y >= plot.y {
            trend(brush, app, metric, plot, color, &mut chart);
            continue;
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
                IconKind::tree_chevron(amount),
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
        let line = Rect::from_edges(content.x, heading.bottom(), content.right(), plot.y);
        let snapshot = &app.snapshot;
        let mut val_buf = crate::format::StackBuf::<32>::new();
        let mut unit_buf = crate::format::StackBuf::<32>::new();
        if metric == Metric::Gpu {
            let gpu = app.performance.gpu(&snapshot.detail);
            if let Some(n) = gpu.filter(|_| line.width >= 126).and_then(|g| g.vram_used) {
                crate::format::write_memory(&mut unit_buf, n);
                unit_buf.push_str(" VRAM");
            }

            match gpu.and_then(|g| g.utilization) {
                Some(v) => val_buf.fmt(format_args!("{v:.0}%")),
                None => val_buf.push_str(UNAVAILABLE),
            }
        } else {
            super::readings::write_metric_reading(
                metric,
                snapshot.current,
                &mut val_buf,
                &mut unit_buf,
            );
            if metric == Metric::Memory && line.width < 100 && !unit_buf.is_empty() {
                unit_buf.clear();
                unit_buf.push_str("GB");
            }
        }

        reading(brush, line, (&val_buf, &unit_buf), size);
        trend(brush, app, metric, plot, color, &mut chart);
    }
    app.performance.line = chart;
}

fn trend(
    brush: &mut Brush,
    app: &mut App,
    metric: Metric,
    plot: Rect,
    color: Rgba,
    chart: &mut stilra_ui::widgets::Sparkline,
) {
    let snapshot = &app.snapshot;
    let selected = app.performance.gpu(&snapshot.detail);
    let history = &snapshot.detail.history;
    let start = history.len().saturating_sub(snapshot.history.len());
    let history = &history[start..];
    let values = history.iter().map(|sample| {
        if metric == Metric::Gpu {
            let id = &selected?.id;
            sample.gpus.iter().find(|gpu| &gpu.id == id)?.utilization
        } else {
            super::readings::metric_sample(metric, sample.summary)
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
    let samples = values.enumerate().map(|(i, value)| {
        let at = history[i].at;
        (at, value.map(|sample| (sample - low) / (high - low)))
    });
    let trend = &mut app.performance.trends[metric as usize];
    trend.update(
        samples,
        std::time::Duration::from_secs(4),
        app.motion.sample(),
    );
    chart.paint_trend(brush, plot, color, trend, 11);
}
