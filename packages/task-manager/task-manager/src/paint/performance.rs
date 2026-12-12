mod plots;
use super::*;
use crate::performance::{Charts, Metric, series::Dashboard};
use stilra_ui::Widgets;

pub(super) fn backdrop(brush: &mut Brush, area: Rect) {
    // Keep dense table readings legible over a frosted window.
    brush.popover(area, 0, false);
    brush.frame(area, 0, alpha(brush.theme.popover, 128), None);
}

/// The window backdrop is uniform. Resolve it once with the current frost
/// setting instead of blending two full layers for every moving pixel.
pub(crate) fn graph_frame(
    widgets: &mut Widgets,
    pixels: &mut [u32],
    region: Rect,
    scale: Scale,
    app: &mut App,
) {
    let point = Rect::new(0, 0, 1, 1);
    let mut color = [0];
    widgets.draw(&mut color, point, Scale::ONE, |brush| {
        backdrop(brush, point)
    });
    pixels.fill(color[0]);
    let layout = app.layout;
    widgets.draw(pixels, region, scale, |brush| contents(brush, app, &layout));
}

// Full-width bands allow packed copies, skipping the static toolbar and footer.
pub(crate) fn graph_regions(app: &App) -> [Rect; 2] {
    let width = app.layout.bounds.width;
    let card = app.layout.cards[0];
    let mut plots = app.performance.plot_damage;
    if app.performance.active && !plots.is_empty() {
        plots.x = 0;
        plots.width = width;
    } else {
        plots = Rect::default();
    }
    let cards = if app.performance.trends.iter().any(|trend| trend.moving()) {
        Rect::from_edges(0, cards::plot(card).y, width, card.bottom())
    } else {
        Rect::default()
    };
    [cards, plots]
}

pub(super) fn paint(brush: &mut Brush, app: &mut App) {
    let Some(data) = &app.performance.dashboard else {
        return;
    };
    let charts = app.charts();
    let mut line = std::mem::take(&mut app.performance.line);

    if brush.painter.clip().y < charts.viewport.y {
        heading(brush, app, &charts, data);
    }
    app.performance.plot_damage = plots::paint(brush, app, &charts, data, &mut line);
    app.performance.line = line;

    let view = &app.performance;
    let track = Rect::new(
        charts.viewport.right() + 6,
        charts.viewport.y + 4,
        4,
        charts.viewport.height - 8,
    );
    scroll_thumb(brush, app, track, view.offset, charts.max_scroll);
    let area = app.layout.footer;
    if !area.intersects(brush.painter.clip()) {
        return;
    }
    let theme = brush.theme;
    brush.frame(area, 0, alpha(theme.card, 4), None);
    brush.separator(Rect { height: 1, ..area });
    let status = inset(area, app.layout.edge, app.layout.edge);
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
        inset(area, charts.viewport.x, 160),
        theme.text2,
    );
}

fn heading(brush: &mut Brush, app: &App, charts: &Charts, data: &Dashboard) {
    let theme = brush.theme;
    let back = charts.processes;
    let target = Hit::Processes;
    tile(brush, app, target, back, Rgba::TRANSPARENT);

    symbol(
        brush,
        IconKind::ChevronLeft,
        back.place(16, 16, 0., 0.5),
        16,
        theme.text2,
    );
    brush.label_left("Processes", BODY, inset(back, 24, 0), theme.text2);
    brush.separator(Rect::new(back.right() + 4, back.y + 8, 1, 16));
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
