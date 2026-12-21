use super::*;
pub(super) fn footer(brush: &mut Brush, app: &App, layout: &Layout) {
    let theme = brush.theme;
    let area = inset(layout.footer, layout.edge, layout.edge);
    brush.frame(layout.footer, 0, alpha(theme.card, 4), None);
    brush.separator(Rect {
        height: 1,
        ..layout.footer
    });
    let top = || {
        app.visible
            .iter()
            .enumerate()
            .filter(|(_, r)| !matches!(r.kind, crate::table::Kind::Member(_)))
    };
    let count: usize = top()
        .map(|(_, r)| match &r.kind {
            crate::table::Kind::Group(summary) => summary.count,
            _ => 1,
        })
        .sum();
    let label = if count == 1 { "process" } else { "processes" };
    let selected = app.count();
    let mut left = format!("{count} {label}");
    let mut x = area.x + brush.text.measure(&left, SMALL);
    brush.label_left(&left, SMALL, area, theme.text2);
    if selected > 0 {
        left = format!("  ·  {selected} selected");
        brush.label_left(&left, SMALL, inset(area, x - area.x, 0), theme.accent_text);
        x += brush.text.measure(&left, SMALL);
    }
    if area.width >= 700 {
        let threads: u64 = top().map(|(i, _)| u64::from(app.row(i).threads)).sum();
        brush.label_left(
            &format!("  ·  {threads} threads"),
            SMALL,
            inset(area, x - area.x, 0),
            theme.text2,
        );
    }
    if area.width >= 560
        && let Some(seconds) = app.snapshot.uptime_secs
    {
        let uptime = format!("Uptime {}h {}m", seconds / 3600, seconds / 60 % 60);
        let width = brush.text.measure(&uptime, SMALL) + 20;
        let clock = area.place(width, area.height, 0.55, 0.);
        symbol(
            brush,
            IconKind::Clock,
            clock.place(14, 14, 0., 0.5),
            14,
            theme.text2,
        );
        brush.label_right(&uptime, SMALL, clock, theme.text2);
    }
    status(brush, app, area);
}
pub(super) fn status(brush: &mut Brush, app: &App, area: Rect) {
    let theme = brush.theme;
    let (status, color) = if app.error.is_some() {
        ("Update failed", theme.danger)
    } else if app.loading {
        ("Loading", theme.text3)
    } else if app.paused {
        ("Paused", theme.accent_text)
    } else {
        ("Live · Every 2 s", theme.positive())
    };
    let width = brush.text.measure(status, SMALL) + 16;
    Badge::dot(
        brush.painter,
        area.place(width, 8, 1., 0.5).place(7, 7, 0., 0.),
        color,
    );
    brush.label_right(status, SMALL, area, theme.text2);
}
