//! Identity line and answer field of the sign-in surface.

use super::{Answer, Control, Layout, View};
use crate::{
    IconKind, Rect, TextStorage,
    interact::State,
    text::Style,
    widgets::{Avatar, Brush, Button, Kind, TextField},
};

pub(super) fn paint_identity<S: TextStorage, O: Copy + Eq>(
    brush: &mut Brush,
    layout: &Layout,
    view: &View<'_, S, O>,
) {
    let theme = brush.theme;

    if view.picture.is_none() {
        Avatar::new(layout.avatar).paint_placeholder(brush);
    }

    brush.label_ellipsized(
        view.user,
        Style::new(layout.px(24), 400),
        layout.name,
        theme.text1,
    );
}

pub(super) fn paint_answer<S: TextStorage, O: Copy + Eq>(
    brush: &mut Brush,
    layout: &Layout,
    view: &View<'_, S, O>,
) {
    let theme = brush.theme;
    let field = layout.answer.offset(view.shake, 0);
    let radius = (field.height / 5).max(1);
    let submit = layout.submit.offset(view.shake, 0);
    let submit_visible = view.enabled.contains(&Control::Submit) && view.answer.submit_visible();
    let label = Style::new((field.height * 36 / 100).max(10), 400);
    let editing = view.field_focused
        && view.focus == Control::Answer
        && view.enabled.contains(&Control::Answer);

    match view.answer {
        Answer::Secret { edit, .. } => {
            TextField::authentication(field, false)
                .scaled()
                .placeholder("Enter Password")
                .reserve_right(submit.width + 10)
                .error(view.failed)
                .pop(view.pop)
                .paint(brush, edit, editing);
        }
        Answer::Visible(answer) => {
            TextField::authentication(field, true)
                .scaled()
                .reserve_right(submit.width + 10)
                .paint(brush, answer, editing);
        }
        Answer::Hidden if submit_visible => {
            Button::new(field, "")
                .radius(radius)
                .focus_gap(3)
                .backdrop(brush, State::default());
            brush.label_left("Continue", label, field.inset(14), theme.text1);
        }
        Answer::Hidden => {}
    }

    let focus_field =
        view.focus == Control::Submit && !submit_visible && view.enabled.contains(&Control::Submit);

    if focus_field && !view.failed {
        Button::new(field, "").radius(radius).focus_gap(3).focus(
            brush,
            State {
                focus: true,
                ..State::default()
            },
        );
    }

    if submit_visible {
        let radius = layout.px(7);
        let (button, state) = view.button(submit, radius, Kind::Secondary, Control::Submit);
        let button = button.fill(theme.hover).focus_gap(0);
        button.backdrop(brush, state);
        button.hover(brush, state);
        brush.painter.glyph(
            0,
            IconKind::ChevronRight,
            submit,
            layout.px(22),
            theme.text1,
        );
        button.focus(
            brush,
            State {
                focus: view.focus == Control::Submit,
                ..State::default()
            },
        );
    }

    let note = Style::new(layout.px(14).max(11), 400);

    if matches!(view.answer, Answer::Secret { caps: true, .. }) {
        brush.caption("Caps Lock", note, layout.caps, theme.text2);
    }

    let color = if view.failed {
        theme.danger
    } else {
        theme.text2
    };

    let area = if matches!(view.answer, Answer::Secret { caps: true, .. }) {
        layout.note
    } else {
        Rect {
            y: layout.caps.y,
            ..layout.note
        }
    };

    if !view.note.is_empty() {
        let line = Rect::new(area.x, area.y, area.width, layout.caps.height);

        if brush.text.measure(view.note, note) <= line.width {
            brush.caption(view.note, note, line, color);
        } else {
            brush.paragraph(view.note, note, area, 2, color);
        }
    }
}
