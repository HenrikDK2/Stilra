use stilra_ui::{Brush, IconKind, Rect, Rgba, text::Style, widgets::Button};

use super::{BODY, SMALL, inset, state, symbol};
use crate::{App, Dialog, Hit, LEVELS, Layout, Menu};

pub(super) fn paint(brush: &mut Brush, app: &App, layout: &Layout) {
    let menu = app.menu.as_ref().or(app.motion.closing_menu.as_ref());
    let dialog = app.dialog.as_ref().or(app.motion.closing_dialog.as_ref());
    if let Some(menu) = menu {
        let opacity = app.motion.popup(false);
        fade(brush, opacity, |brush| context(brush, app, menu, opacity));
    }
    if let Some(dialog) = dialog {
        let opacity = app.motion.popup(true);
        brush.tint(layout.bounds, 0, brush.theme.overlay_scrim, opacity);
        fade(brush, opacity, |brush| panel(brush, app, dialog, opacity));
    } else if menu.is_none()
        && let Some(message) = app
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

// Fade theme tokens together without capturing the underlying window or
// retaining any buffer. The original widget paint path takes over at rest.
fn fade(brush: &mut Brush, opacity: f32, paint: impl FnOnce(&mut Brush)) {
    if opacity == 1. {
        return paint(brush);
    }
    if opacity <= 0. {
        return;
    }
    let mut t = brush.theme.clone();
    for color in [
        &mut t.text1,
        &mut t.text2,
        &mut t.text3,
        &mut t.accent_text,
        &mut t.accent,
        &mut t.soft,
        &mut t.hover,
        &mut t.card,
        &mut t.danger,
        &mut t.border,
        &mut t.focus,
        &mut t.separator,
        &mut t.ink,
    ] {
        color.alpha = (f32::from(color.alpha) * opacity).round() as u8;
    }
    paint(&mut brush.painter.widgets(brush.text, &t));
}

fn backdrop(brush: &mut Brush, area: Rect, radius: i32, margin: i32, opacity: f32) {
    if opacity == 1. {
        brush.shadowed_popover(area, radius, margin);
    } else {
        let theme = brush.theme;
        brush.tint(
            area.inset(-margin / 2),
            radius + margin / 2,
            theme.shadow,
            opacity * 0.35,
        );
        // Establish contrast before the foreground text becomes legible.
        let coverage = 1. - (1. - opacity).powi(3);
        let tint = super::alpha(theme.popover, (coverage * 255.).round() as u8);
        brush.frame(area, radius, tint, Some(theme.border));
    }
    brush.frame(area.inset(1), radius - 1, brush.theme.card, None);
}

fn context(brush: &mut Brush, app: &App, menu: &Menu, opacity: f32) {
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
    backdrop(brush, menu.bounds, 12, 8, opacity);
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
    if let Some(levels) = menu.levels.or(app.motion.closing_levels) {
        let reveal = app.motion.submenu();
        fade(brush, reveal, |brush| {
            backdrop(brush, levels, 12, 8, opacity * reveal);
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
        });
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
    Button::tile(area, fill)
        .radius(8)
        .focus_gap(0)
        .pointer_tint(if highlight { 0. } else { super::tint(app, hit) })
        .paint(brush, status);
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

fn panel(brush: &mut Brush, app: &App, dialog: &Dialog, opacity: f32) {
    let theme = brush.theme;
    let area = dialog.bounds;
    let destructive = dialog.destructive();
    backdrop(brush, area, 16, 12, opacity);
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
        .pointer_tint(super::tint(app, Hit::Cancel))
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
        button
            .pointer_tint(super::tint(app, Hit::Confirm))
            .paint(brush, state(app, Hit::Confirm));
    }
}
