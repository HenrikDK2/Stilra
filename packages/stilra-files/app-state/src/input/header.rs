use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, Segmented},
};

use files_dialogs::layout::{HeaderButton, Layout};

/// Pointer and enablement amounts of the header buttons and the view toggle.
#[derive(Clone, Copy)]
pub struct HeaderAmounts {
    pub tints: [f32; 6],
    pub enabled: [f32; 6],
    pub view_tints: [f32; 2],
}

pub fn paint_header(
    brush: &mut Brush,
    layout: Layout,
    feedback: HeaderAmounts,
    view_toggle: &mut Segmented<[IconKind; 2]>,
    now: u64,
) {
    let HeaderAmounts {
        tints,
        enabled,
        view_tints,
    } = feedback;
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
    brush.separator(Rect::new(area.x, area.bottom() - 1, area.width, 1));

    let toggle = layout.view_toggle();

    if toggle.intersects(brush.painter.clip()) {
        view_toggle.paint_pointer_feedback(brush, toggle, now, |index| view_tints[index]);
    }
}
