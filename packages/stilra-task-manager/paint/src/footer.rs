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
            .filter(|(_, r)| !matches!(r.kind, task_views::table::Kind::Member(_)))
    };
    let count: usize = top()
        .map(|(_, r)| match &r.kind {
            task_views::table::Kind::Group(summary) => summary.count,
            _ => 1,
        })
        .sum();
    let label = if count == 1 { "process" } else { "processes" };
    let selected = app.count();
    let mut buf = crate::format::StackBuf::<64>::new();
    buf.fmt(format_args!("{count} {label}"));
    let mut x = area.x + brush.text.measure(&buf, SMALL);
    brush.label_left(&buf, SMALL, area, theme.text2);
    if selected > 0 {
        buf.clear();
        buf.fmt(format_args!("  ·  {selected} selected"));
        brush.label_left(&buf, SMALL, inset(area, x - area.x, 0), theme.accent_text);
        x += brush.text.measure(&buf, SMALL);
    }
    if area.width >= 700 {
        let threads: u64 = top().map(|(i, _)| u64::from(app.row(i).threads)).sum();
        buf.clear();
        buf.fmt(format_args!("  ·  {threads} threads"));
        brush.label_left(&buf, SMALL, inset(area, x - area.x, 0), theme.text2);
    }
    if area.width >= 560
        && let Some(seconds) = app.snapshot.uptime_secs
    {
        buf.clear();
        buf.fmt(format_args!(
            "Uptime {}h {}m",
            seconds / 3600,
            seconds / 60 % 60
        ));
        let width = brush.text.measure(&buf, SMALL) + 20;
        let clock = area.place(width, area.height, 0.55, 0.);
        symbol(
            brush,
            IconKind::Clock,
            clock.place(14, 14, 0., 0.5),
            14,
            theme.text2,
        );
        brush.label_right(&buf, SMALL, clock, theme.text2);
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
