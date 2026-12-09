use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, Segmented},
};

use crate::app::layout::{HeaderButton, Layout};

pub(in crate::app) fn paint_header(
    brush: &mut Brush,
    layout: Layout,
    (tints, enabled): ([f32; 6], [f32; 6]),
    view_tints: [f32; 2],
    view_toggle: &mut Segmented<[IconKind; 2]>,
    now: u64,
) {
    for ((button, tint), enabled) in HeaderButton::ALL.into_iter().zip(tints).zip(enabled) {
        let state = State {
            disabled: enabled < 1.0,
            ..State::default()
        };

        Button::icon(layout.header_button(button), button.icon(), 0)
            .radius(7)
            .enabled_amount(enabled)
            .pointer_tint(tint)
            .paint(brush, state);
    }

    let area = layout.header;
    brush.painter.line(
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
        brush.theme.separator,
    );

    let toggle = layout.view_toggle();

    if toggle.intersects(brush.painter.clip()) {
        view_toggle.paint_pointer_feedback(brush, toggle, now, |index| view_tints[index]);
    }
}
