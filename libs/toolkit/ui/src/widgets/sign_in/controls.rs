//! Switch, session and power controls of the sign-in surface.

use super::{Control, Layout, PointerPaint, PointerTarget, View};
use crate::{
    IconKind, Rect, TextStorage,
    text::Style,
    widgets::{Brush, Kind, Tooltip},
};

pub(super) fn paint_switches<S: TextStorage, O: Copy + Eq>(
    brush: &mut Brush,
    layout: &Layout,
    view: &View<'_, S, O>,
) {
    let theme = brush.theme;
    let label = Style::new(layout.px(15).max(11), 500);
    let radius = layout.px(11);

    if let Some(text) = view.account_control
        && view.accounts.is_none()
    {
        view.paint_button(brush, layout.user, radius, Kind::Glass, Control::User);
        brush.caption(text, label, layout.user, theme.text1);
    }

    let session = layout.session;
    view.paint_button(brush, session, radius, Kind::Glass, Control::Session);
    let arrow = session.place(session.height, session.height, 1.0, 0.5);
    let text = Rect::from_edges(
        session.x + layout.px(11),
        session.y,
        arrow.x,
        session.bottom(),
    );
    brush.label_left(view.session, label, text, theme.text2);
    brush
        .painter
        .glyph(1, IconKind::ChevronUp, arrow, layout.px(16), theme.text2);

    if let Some(cursor) = view.menu {
        for (index, row) in layout.session_rows(cursor, view.sessions.len()) {
            brush.prefiltered_glass(row, layout.px(10), theme.popover, false);

            if index == cursor {
                brush.painter.fill(row, layout.px(10), theme.hover);
            }

            let amount = PointerPaint::amount_in(view.pointer, PointerTarget::Session(index));
            brush.tint(row, layout.px(10), theme.hover, amount);
            brush.label_left(&view.sessions[index], label, row.inset(7), theme.text1);
        }
    }
}

pub(super) fn paint_power<S: TextStorage, O: Copy + Eq>(
    brush: &mut Brush,
    layout: &Layout,
    view: &View<'_, S, O>,
) {
    let theme = brush.theme;

    for (control, glyph, label) in [
        (Control::Suspend, IconKind::Moon, "Sleep"),
        (Control::Reboot, IconKind::Restart, "Restart"),
        (Control::PowerOff, IconKind::Power, "Shut Down"),
    ] {
        let bounds = layout.bounds(control);

        if bounds.is_empty() {
            continue;
        }

        let enabled = view.enabled.contains(&control);
        let ink = if enabled { theme.text1 } else { theme.text3 };
        let radius = layout.px(11);
        view.paint_button(brush, bounds, radius, Kind::Glass, control);
        brush
            .painter
            .glyph(2 + control as usize, glyph, bounds, layout.px(21), ink);

        if view.focus == control && enabled {
            let edge = layout.px(20);
            let limits = Rect::new(edge, 0, layout.clock.width - 2 * edge, 10_000);
            Tooltip::new(label)
                .style(Style::new(layout.px(14).max(10), 500))
                .above(brush, bounds, limits);
        }
    }
}
