use stilra_ui::{
    Brush, IconKind, Rect,
    text::Style,
    widgets::{Button, Menu as Popup, PopupItem},
};

use super::{BODY, inset, state, symbol};
use crate::{App, Dialog, Hit, Item, Layout, Menu};

pub(super) fn paint(brush: &mut Brush, app: &mut App, layout: &Layout) {
    if let Some(dialog) = &mut app.dialog {
        dialog.layout_details(brush, layout.bounds, app.motion.enabled());
        app.track_pointer();
    }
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
        &mut t.shadow,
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
        *color = color.faded(opacity);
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
    let left = menu.bounds.right() + task_views::popup::LEVEL_SPACE > app.layout.bounds.right();
    let mut rows = Menu::actions(&menu.title, app.eligible().count() == 1, left);
    for (row, &item) in rows[1..].iter_mut().zip(Item::ORDER) {
        row.enabled = app.enabled(Hit::Menu(item));
    }
    page(brush, app, menu.bounds, opacity, &rows, |i| {
        if i == 0 {
            Hit::None
        } else {
            Hit::Menu(Item::ORDER[i - 1])
        }
    });
    if let Some(levels) = menu.levels.or(app.motion.closing_levels) {
        let reveal = app.motion.submenu();
        fade(brush, reveal, |brush| {
            let rows = menu.priorities();
            page(brush, app, levels, opacity * reveal, &rows, |i| {
                Hit::Level(rows.len() - 1 - i)
            });
        });
    }
}

fn page(
    brush: &mut Brush,
    app: &App,
    bounds: Rect,
    opacity: f32,
    rows: &[PopupItem<'_>],
    hit: impl Fn(usize) -> Hit,
) {
    let mut view = Popup::popup().quiet_focus();
    view.popup_tints((0..rows.len()).map(|i| {
        let target = hit(i);
        if target == Hit::None {
            0.
        } else if (target == app.focus && app.hover == Hit::None)
            || (target == Hit::Menu(Item::Priority)
                && app.menu.as_ref().is_some_and(|m| m.levels.is_some()))
        {
            1.
        } else {
            super::tint(app, target)
        }
    }));
    view.popup_opacity(opacity);
    view.paint_popup(
        brush,
        bounds.inset(-Popup::POPUP_SHADOW),
        None,
        rows.len(),
        |i| rows[i],
    );
}

fn panel(brush: &mut Brush, app: &App, dialog: &Dialog, opacity: f32) {
    let theme = brush.theme;
    let area = dialog.bounds;
    let destructive = dialog.destructive();
    backdrop(brush, area, 16, 12, opacity);
    let content = inset(area, 24, 24);
    let title = Rect {
        height: dialog.header,
        ..content
    };
    let (heading, ink) = if destructive {
        (IconKind::DoNotDisturb, theme.danger)
    } else {
        (IconKind::Properties, theme.accent_text)
    };
    symbol(brush, heading, title.place(22, 22, 0., 0.5), 22, ink);
    let reserve = if dialog.list.is_some() {
        dialog.copy.feedback().paint(brush, title);
        stilra_ui::widgets::CopyFeedback::reserve(brush.text)
    } else {
        0
    };
    brush.label_left(
        &dialog.title,
        Style::new(19, 400),
        inset(title, 34, reserve),
        theme.text1,
    );
    let separator = Rect::new(content.x, title.bottom(), content.width, 1);
    brush.separator(separator);
    if let Some(list) = &dialog.list {
        list.paint_properties(brush, dialog.body, &dialog.lines, |index| {
            (state(app, Hit::Property(index)), dialog.copy.for_row(index))
        });
    } else {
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
    }
    brush.separator(Rect {
        y: area.bottom() - dialog.footer,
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

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn layout_retargets_a_stationary_pointer_over_a_new_property() {
    use stilra_ui::{Shapes, Text, Theme, Widgets};
    let mut app = crate::tests::fixture();
    app.select(0, stilra_app::wl::KeyMods::NONE);
    app.popup_action(Hit::Details);
    let layout = app.layout;
    let area = layout.bounds;
    let mut shapes = Shapes::default();
    let mut text = Text::hermetic();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let mut pixels = vec![0; (area.width * area.height) as usize];
    widgets.draw(&mut pixels, area, stilra_ui::Scale::ONE, |brush| {
        paint(brush, &mut app, &layout);
        let dialog = app.dialog.as_ref().unwrap();
        let (index, target) = dialog
            .targets
            .iter()
            .enumerate()
            .find(|(i, r)| !r.is_empty() && dialog.property(*i).is_some())
            .unwrap();
        app.pointer = Some(target.center());
        app.hover = Hit::None;
        paint(brush, &mut app, &layout);
        assert_eq!(app.hover, Hit::Property(index));
    });
}
