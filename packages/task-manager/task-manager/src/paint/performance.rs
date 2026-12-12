mod plots;
use super::*;
use crate::performance::{Charts, Metric, series::Dashboard};

pub(super) fn tabs(brush: &mut Brush, app: &App) {
    let frame = app.layout.tabs();
    brush.frame(frame, 10, brush.theme.card, Some(brush.theme.separator));
    for (hit, area) in app.layout.title_controls().take(2) {
        let label = if hit == Hit::Processes {
            "Processes"
        } else {
            "Performance"
        };
        let style = if frame.width < 210 { SMALL } else { BODY };
        super::tab(brush, app, hit, area, label, style);
    }
}

pub(super) fn paint(brush: &mut Brush, app: &mut App) {
    let Some(data) = &app.performance.dashboard else {
        return;
    };
    let charts = app.charts();
    let mut line = std::mem::take(&mut app.performance.line);
    resources(brush, app, &charts, &mut line);
    heading(brush, app, &charts, data);
    plots::paint(brush, app, &charts, data, &mut line);
    app.performance.line = line;

    let view = &app.performance;
    let track = Rect::new(
        charts.viewport.right() + 6,
        charts.viewport.y + 4,
        4,
        charts.viewport.height - 8,
    );
    brush.scroll_thumb_feedback(track, view.offset, charts.max_scroll, 0.48);
    let area = app.layout.footer;
    let theme = brush.theme;
    brush.frame(area, 0, alpha(theme.card, 4), None);
    brush.separator(Rect { height: 1, ..area });
    let status = Rect::new(0, area.y, 148, area.height);
    footer::status(brush, app, status);
    let caption = match view.inspected {
        Some(at) => format!(
            "Inspecting   ·   {:.1} s ago",
            app.snapshot
                .detail
                .current
                .at
                .saturating_sub(at)
                .as_secs_f64()
        ),
        None if area.width < 840 => "←  →   Inspect history".into(),
        None => "Move over a graph or use ←  → to inspect a sample".into(),
    };
    brush.label_left(
        &caption,
        SMALL,
        inset(area, charts.viewport.x.max(176), 12),
        theme.text2,
    );
}

fn resources(
    brush: &mut Brush,
    app: &App,
    charts: &Charts,
    line: &mut stilra_ui::widgets::Sparkline,
) {
    let theme = brush.theme;
    let rail = charts.rail;
    let side = rail.width < app.layout.bounds.width;
    if side {
        brush.frame(rail, 0, alpha(theme.card, 4), None);
        brush.separator(Rect::new(rail.right(), rail.y, 1, rail.height));
    }
    for (metric, area) in Metric::ALL.into_iter().zip(charts.resources) {
        let target = Hit::Card(metric);
        let selected = metric == app.performance.metric;
        let (name, glyph, color) = metric.style(theme);
        let amount = app.motion.selection(target, selected);
        brush.frame(
            area,
            12,
            alpha(color, (22. * amount) as u8),
            Some(alpha(color, (108. * amount) as u8)),
        );
        brush.tint(area, 12, theme.hover, tint(app, target));
        if app.focus == target {
            brush.focus_ring(area, 12);
        }
        let ink = theme.text1.lerp(color, amount);
        if !side {
            brush.caption(name, BODY, area, ink);
            continue;
        }
        let title = inset(Rect { height: 36, ..area }, 12, 12);
        symbol(brush, glyph, title.place(18, 18, 0., 0.5), 18, color);
        let heading = inset(title, 26, 0);
        brush.label_left(name, Style::new(14, 400), heading, ink);
        let gpu = app.performance.gpu(&app.snapshot.detail);
        let reading = if metric == Metric::Gpu {
            let vram = gpu.and_then(|g| g.vram_used.zip(g.vram_total)).map_or_else(
                || "VRAM   —".into(),
                |(used, total)| {
                    format!(
                        "VRAM   {} / {}",
                        memory(used).trim_end_matches(" GB"),
                        memory(total).replace(".00 GB", " GB")
                    )
                },
            );
            brush.label_right(&vram, SMALL, inset(title, 64, 0).offset(0, 28), theme.text2);
            gpu.and_then(|g| g.utilization)
                .map_or_else(|| UNAVAILABLE.into(), |v| format!("{v:.0}%"))
        } else {
            let (value, unit) = metric.reading(app.snapshot.current);
            format!("{value} {unit}")
        };
        brush.label_left(
            &reading,
            Style::new(19, 400),
            title.offset(0, 26),
            theme.text1,
        );
        cards::trend(
            brush,
            app,
            metric,
            Rect::new(title.x, area.y + 58, title.width, 29),
            color,
            line,
        );
    }
    if side && rail.height >= 672 {
        let start = rail.bottom() - 176;
        brush.separator(Rect::new(24, start, 200, 1));
        brush.label_left(
            "System",
            Style::new(15, 400),
            Rect::new(28, start + 12, 192, 32),
            theme.text1,
        );
        let point = &app.snapshot.detail.current;
        let load = [point.load_1, point.load_5, point.load_15]
            .map(|v| v.map_or_else(|| UNAVAILABLE.to_owned(), |v| format!("{v:.2}")))
            .join("  ");

        let rows = &app.snapshot.processes;
        let threads: u64 = rows.iter().map(|p| u64::from(p.threads)).sum();
        let uptime = app.snapshot.uptime_secs.map_or_else(
            || UNAVAILABLE.into(),
            |s| format!("{}h {}m", s / 3600, s / 60 % 60),
        );
        for (i, (label, value)) in [
            ("Processes", rows.len().to_string()),
            ("Threads", threads.to_string()),
            ("Uptime", uptime),
            ("Load", load),
        ]
        .into_iter()
        .enumerate()
        {
            let row = Rect::new(28, start + 46 + i as i32 * 28, rail.width - 56, 28);
            brush.label_left(label, BODY, row, theme.text2);
            brush.label_right(&value, BODY, row, theme.text1);
        }
    }
}

fn heading(brush: &mut Brush, app: &App, charts: &Charts, data: &Dashboard) {
    let theme = brush.theme;
    let (name, _, _) = app.performance.metric.style(theme);
    brush.label_left(name, Style::new(24, 400), charts.heading, theme.text1);
    let mut area = charts.subtitle;
    if charts.multiple_gpus {
        tile(brush, app, Hit::NextGpu, area, Rgba::TRANSPARENT);
        symbol(
            brush,
            IconKind::ChevronRight,
            area.place(16, 16, 1., 0.5),
            16,
            theme.text2,
        );
        area = inset(area, 4, 24);
    }
    brush.label_left(&data.subtitle, BODY, area, theme.text2);
    for (i, area) in charts.ranges.into_iter().enumerate() {
        super::tab(
            brush,
            app,
            Hit::TimeRange(i),
            area,
            ["1 min", "5 min", "15 min"][i],
            BODY,
        );
    }
}
