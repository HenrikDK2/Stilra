//! Painting uses exactly the layout and indices used by input dispatch.

use stilra_ui::{
    Brush, IconKind, Rect, Rgba, Scale, Text, Theme,
    interact::State,
    text::Style,
    widgets::{Badge, Button, IconDisc, Tab, TextField},
};

use crate::{App, Hit, Layout};

mod cards;
mod overlay;
mod table;
#[cfg(test)]
mod tests;
pub(crate) use cards::{memory, percent, rate};

const BODY: Style = Style::new(13, 400);
const SMALL: Style = Style::new(12, 400);
const UNAVAILABLE: &str = "—";

fn alpha(color: Rgba, alpha: u8) -> Rgba {
    Rgba { alpha, ..color }
}

fn green(theme: &Theme) -> Rgba {
    if theme.prefers_dark() {
        Rgba::opaque(121, 212, 164)
    } else {
        Rgba::opaque(27, 115, 77)
    }
}

fn inset(rect: Rect, left: i32, right: i32) -> Rect {
    Rect::new(
        rect.x + left,
        rect.y,
        (rect.width - left - right).max(0),
        rect.height,
    )
}

fn state(app: &App, target: Hit) -> State {
    State {
        hover: app.hover == target,
        pressed: app.pressed == target && app.hover == target,
        focus: app.focus == target,
        disabled: !app.enabled(target),
        ..State::default()
    }
}

fn symbol(brush: &mut Brush, kind: IconKind, area: Rect, size: i32, color: Rgba) {
    IconDisc::new(area, kind, 0)
        .fill(Rgba::TRANSPARENT)
        .size(size)
        .ink(color)
        .paint(brush);
}

fn tile(brush: &mut Brush, area: Rect, state: State, fill: Rgba) {
    let button = Button::flat_tile(area).fill(fill);
    button.paint(brush, state);
    if state.pressed && !state.disabled {
        brush.frame(area, 8, brush.theme.hover, None);
    }
}

pub(crate) fn draw(brush: &mut Brush, app: &mut App, layout: &Layout) {
    // Keep dense table readings legible over a frosted window.
    brush.popover(layout.bounds, 0, false);
    brush.frame(layout.bounds, 0, alpha(brush.theme.popover, 128), None);
    titlebar(brush, app, layout);
    cards::paint(brush, &app.snapshot, layout.cards);
    toolbar(brush, app, layout);
    table::paint(brush, app, layout);
    footer(brush, app, layout);
    overlay::paint(brush, app, layout);
}

pub(crate) fn search(layout: &Layout) -> TextField<'static> {
    let area = layout.search;
    TextField::new(inset(area, 36, 0))
        .unframed()
        .rounded(8, 0)
        .style(BODY)
        .placeholder(if area.width < 220 {
            "Search"
        } else {
            "Search by name or PID"
        })
        .reserve_right(if area.width < 260 { 36 } else { 56 })
}

fn search_box(brush: &mut Brush, app: &App, layout: &Layout) {
    let theme = brush.theme;
    let area = layout.search;
    let focused = app.focus == Hit::Search;
    let edge = if focused {
        theme.focus
    } else {
        theme.separator
    };
    brush.frame(area, 8, theme.card, Some(edge));
    let icon = inset(area, 12, 0).place(16, 16, 0., 0.5);
    symbol(brush, IconKind::Search, icon, 16, theme.text2);
    search(layout).paint(brush, &app.query, focused);
    if !app.query.is_empty() {
        Button::glyph(layout.clear, IconKind::Close, 1, 16).paint(brush, state(app, Hit::Clear));
    } else if area.width >= 260 && !focused {
        let shortcut = inset(area, 0, 8).place(42, 20, 1., 0.5);
        brush.frame(shortcut, 4, theme.empty, Some(theme.highlight));
        brush.caption("Ctrl F", Style::new(11, 400), shortcut, theme.text2);
    }
}

fn titlebar(brush: &mut Brush, app: &App, layout: &Layout) {
    let theme = brush.theme;
    let height = layout.search.center().1 * 2;
    let title = Rect::new(layout.edge, 0, layout.search.x - layout.edge - 8, height);
    symbol(
        brush,
        IconKind::Activity,
        title.place(24, 24, 0., 0.5),
        24,
        theme.accent_text,
    );
    if title.width >= 132 {
        let size = if title.width < 168 { 15 } else { 17 };
        brush.label_left(
            "Task Manager",
            Style::new(size, 400),
            inset(title, 36, 0),
            theme.text1,
        );
    }
    search_box(brush, app, layout);
    let (label, icon) = if app.paused {
        ("Resume", IconKind::Play)
    } else {
        ("Pause", IconKind::Pause)
    };
    action(brush, app, Hit::Pause, layout.pause, icon, label);
    if !layout.minimize.is_empty() {
        let x = (layout.minimize.x + layout.pause.right()) / 2;
        brush.separator(Rect::new(x, height / 2 - 8, 1, 16));
        Button::glyph(layout.minimize, IconKind::Minus, 0, 16)
            .paint(brush, state(app, Hit::Minimize));
    }
    if !layout.close.is_empty() {
        if app.hover == Hit::Close {
            brush.frame(layout.close, 8, alpha(theme.danger, 150), None);
        }
        Button::glyph(layout.close, IconKind::Close, 0, 16).paint(brush, state(app, Hit::Close));
    }
    brush.separator(Rect::new(0, height - 1, layout.bounds.width, 1));
}

fn action(brush: &mut Brush, app: &App, target: Hit, area: Rect, icon: IconKind, label: &str) {
    if area.is_empty() {
        return;
    }
    let theme = brush.theme;
    let status = state(app, target);
    let (fill, ink, border) = match target {
        Hit::Pause if app.paused => (theme.soft, theme.accent_text, None),
        Hit::Pause => (Rgba::TRANSPARENT, theme.text2, None),
        Hit::End if !status.disabled => (
            alpha(theme.danger, 20),
            theme.danger,
            Some(alpha(theme.danger, 24)),
        ),
        _ => (theme.card, theme.text1, Some(theme.highlight)),
    };
    let ink = if status.disabled { theme.text3 } else { ink };
    brush.frame(area, 8, fill, border);
    tile(brush, area, status, Rgba::TRANSPARENT);
    let (icon_area, caption, style) =
        action_content(brush.text, brush.painter.scale(), area, label);
    symbol(brush, icon, icon_area, 16, ink);
    if !caption.is_empty() {
        brush.label_left(label, style, caption, ink);
    }
}

fn action_content(text: &mut Text, scale: Scale, area: Rect, label: &str) -> (Rect, Rect, Style) {
    if area.width <= 40 {
        return (area, Rect::default(), BODY);
    }
    let mut style = BODY;
    loop {
        // The text mask includes a physical pixel of padding on each side.
        let width = scale.logical_ceil(text.measure(label, style.scaled(scale)) + 2);
        let pad = (area.width - width - 24) / 2;
        if pad >= 4 || style.px <= 11 {
            let content = inset(area, pad.max(4), 4);
            return (content.place(16, 16, 0., 0.5), inset(content, 24, 0), style);
        }
        style.px -= 1;
    }
}

fn toolbar(brush: &mut Brush, app: &App, layout: &Layout) {
    let small = layout.bounds.width < 690;
    let labels = [
        if layout.filters[0].width < 94 {
            "All"
        } else {
            "All processes"
        },
        "Applications",
        "Background",
        "System",
    ];
    for (index, area) in layout.filters.into_iter().enumerate() {
        let mut status = state(app, Hit::Filter(index));
        status.selected = index == app.filter;
        Tab::new(area, labels[index])
            .style(if small { SMALL } else { BODY })
            .pointer_tint(if status.pressed { 1. } else { 0. })
            .paint(brush, status);
    }
    action(
        brush,
        app,
        Hit::Details,
        layout.details,
        IconKind::Properties,
        "Details",
    );
    let count = app.eligible().count();
    let end = if count > 1 {
        format!("End ({count})")
    } else {
        "End process".to_owned()
    };
    action(
        brush,
        app,
        Hit::End,
        layout.end,
        IconKind::DoNotDisturb,
        &end,
    );
}

fn footer(brush: &mut Brush, app: &App, layout: &Layout) {
    let theme = brush.theme;
    let area = inset(layout.footer, layout.edge, layout.edge);
    brush.frame(layout.footer, 0, alpha(theme.card, 4), None);
    brush.separator(Rect {
        height: 1,
        ..layout.footer
    });
    let count = app.visible.len();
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
        let threads: u64 = app
            .visible
            .iter()
            .map(|&i| u64::from(app.snapshot.processes[i].threads))
            .sum();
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
    let (status, color) = if app.error.is_some() {
        ("Update failed", theme.danger)
    } else if app.loading {
        ("Loading", theme.text3)
    } else if app.paused {
        ("Paused", theme.accent_text)
    } else {
        ("Live · Every 2 s", green(theme))
    };
    let width = brush.text.measure(status, SMALL) + 16;
    Badge::dot(
        brush.painter,
        area.place(width, 8, 1., 0.5).place(7, 7, 0., 0.),
        color,
    );
    brush.label_right(status, SMALL, area, theme.text2);
}
