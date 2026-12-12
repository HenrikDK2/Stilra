use stilra_ui::{Brush, IconKind, Rect, Rgba, text::Style, widgets::Button};

use super::{BODY, SMALL, inset, state, symbol, tile};
use crate::{App, Dialog, Hit, LEVELS, Layout, Menu};

pub(super) fn paint(brush: &mut Brush, app: &App, layout: &Layout) {
    if let Some(dialog) = &app.dialog {
        brush.frame(layout.bounds, 0, brush.theme.overlay_scrim, None);
        panel(brush, app, dialog);
    } else if let Some(menu) = &app.menu {
        context(brush, app, menu);
    } else if let Some(message) = app
        .notice
        .as_ref()
        .or(app.error.as_ref().filter(|_| !app.visible.is_empty()))
    {
        let width = (brush.text.measure(message, BODY) + 32).min(layout.list.width - 24);
        let toast = layout.list.place(width, 44, 0.5, 1.).offset(0, -16);
        brush.shadowed_popover(toast, 12, 8);
        brush.label_ellipsized(message, BODY, inset(toast, 12, 12), brush.theme.text1);
    }
}

fn context(brush: &mut Brush, app: &App, menu: &Menu) {
    let theme = brush.theme;
    let labels = [
        ("Details", IconKind::Properties, "Enter"),
        ("Copy details", IconKind::Copy, "Ctrl+C"),
        ("Set priority", IconKind::ChevronUp, ""),
        ("Suspend", IconKind::Pause, ""),
        ("Resume", IconKind::Play, ""),
        ("End processes…", IconKind::DoNotDisturb, "Del"),
        ("Force end…", IconKind::Close, ""),
    ];
    brush.shadowed_popover(menu.bounds, 12, 8);
    brush.frame(menu.bounds.inset(1), 11, theme.card, None);
    let title = Rect {
        height: 42,
        ..menu.bounds
    };
    brush.label_left(&menu.title, SMALL, inset(title, 16, 16), theme.accent_text);
    for index in [0, 2, 5] {
        let y = menu.items[index].y - 5;
        brush.separator(Rect::new(menu.bounds.x + 12, y, menu.bounds.width - 24, 1));
    }
    for (index, (label, glyph, shortcut)) in labels.into_iter().enumerate() {
        let area = menu.items[index];
        let open = index == 2 && menu.levels.is_some();
        let ink = menu_row(brush, app, area, Hit::Item(index), open);
        let content = inset(area, 10, 10);
        let label = if index == 5 && app.eligible().count() == 1 {
            "End process…"
        } else {
            label
        };
        symbol(brush, glyph, content.place(16, 16, 0., 0.5), 16, ink);
        brush.label_left(label, BODY, inset(content, 26, 48), ink);
        if index == 2 {
            let arrow =
                if menu.bounds.right() + crate::popup::LEVEL_SPACE > app.layout.bounds.right() {
                    IconKind::ChevronLeft
                } else {
                    IconKind::ChevronRight
                };
            symbol(
                brush,
                arrow,
                content.place(16, 16, 1., 0.5),
                16,
                theme.text2,
            );
        } else {
            brush.label_right(shortcut, SMALL, content, theme.text2);
        }
    }
    if let Some(levels) = menu.levels {
        brush.shadowed_popover(levels, 12, 8);
        brush.frame(levels.inset(1), 11, theme.card, None);
        for (index, label) in LEVELS.into_iter().enumerate() {
            let area = menu.choices[index];
            let checked = menu.checked == Some(index);
            let ink = menu_row(brush, app, area, Hit::Level(index), checked);
            if checked {
                let icon = inset(area, 10, 0).place(16, 16, 0., 0.5);
                symbol(brush, IconKind::Check, icon, 16, ink);
            }
            brush.label_left(label, BODY, inset(area, 36, 8), ink);
        }
    }
}

fn menu_row(brush: &mut Brush, app: &App, area: Rect, hit: Hit, active: bool) -> Rgba {
    let theme = brush.theme;
    let mut status = state(app, hit);
    let focused = status.focus && app.hover == Hit::None;
    status.focus = false;
    let highlight = focused || (active && hit == Hit::Item(2));
    let fill = if highlight {
        theme.soft
    } else {
        Rgba::TRANSPARENT
    };
    if highlight {
        status.hover = false;
    }
    tile(brush, area, status, fill);
    if status.disabled {
        theme.text3
    } else if matches!(hit, Hit::Item(5 | 6)) {
        theme.danger
    } else if active || focused {
        theme.accent_text
    } else {
        theme.text1
    }
}

fn panel(brush: &mut Brush, app: &App, dialog: &Dialog) {
    let theme = brush.theme;
    let area = dialog.bounds;
    let destructive = !matches!(dialog.action, None | Some("Next"));
    brush.shadowed_popover(area, 16, 12);
    brush.frame(area.inset(1), 15, theme.card, None);
    let content = inset(area, 24, 24);
    let title = Rect {
        height: 58,
        ..content
    };
    let (heading, ink) = if destructive {
        (IconKind::DoNotDisturb, theme.danger)
    } else {
        (IconKind::Properties, theme.accent_text)
    };
    symbol(brush, heading, title.place(22, 22, 0., 0.5), 22, ink);
    brush.label_left(
        &dialog.title,
        Style::new(19, 400),
        inset(title, 34, 0),
        theme.text1,
    );
    let separator = Rect::new(content.x, title.bottom(), content.width, 1);
    brush.separator(separator);
    for (index, (label, value)) in dialog.lines.iter().enumerate() {
        let row = Rect::new(
            content.x,
            content.y + 64 + 28 * index as i32,
            content.width,
            28,
        );
        if label.is_empty() {
            brush.label_left(value, BODY, row, theme.text2);
        } else {
            let width = brush.text.measure(value, BODY).min(row.width - 112);
            brush.label_left(label, BODY, inset(row, 0, width + 16), theme.text2);
            brush.label_right(
                value,
                BODY,
                inset(row, row.width - width - 4, 0),
                theme.text1,
            );
        }
    }
    brush.separator(Rect {
        y: area.bottom() - 70,
        ..separator
    });
    let cancel = if destructive { "Cancel" } else { "Close" };
    Button::new(dialog.cancel, cancel)
        .radius(8)
        .focus_gap(2)
        .paint(brush, state(app, Hit::Cancel));
    if let Some(action) = dialog.action {
        let confirm = Button::new(dialog.confirm, action)
            .primary()
            .radius(8)
            .focus_gap(2);
        let button = if destructive {
            confirm.fill(theme.danger)
        } else {
            confirm
        };
        button.paint(brush, state(app, Hit::Confirm));
    }
}
