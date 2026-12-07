use super::{Dialog, FIELD_HEIGHT};
use stilra_app::Size;
use stilra_ui::{
    Brush, Rect,
    interact::State,
    text::Style,
    widgets::{Checkbox, DialogActions, DialogCard, DialogHeading, FormNotice, LabeledInput},
};

impl Dialog {
    pub(super) fn heading(size: Size) -> Rect {
        Rect::new(20, 20, (size.width as i32 - 40).max(0), 44)
    }

    pub(super) fn size(&self) -> Size {
        let height = 152
            + FIELD_HEIGHT * self.edit_count() as i32
            + 48 * i32::from(self.challenge.is_some())
            + 32 * i32::from(self.remember.is_some());

        Size::new(crate::view::WIDTH, height as u32)
    }

    pub(super) fn paint(&self, brush: &mut Brush, size: Size, focused: bool) {
        let panel = DialogCard::within(
            Rect::new(0, 0, size.width as i32, size.height as i32),
            size.height as i32,
        );
        panel.paint_bordered(brush);
        let row = |top, height| Rect::new(20, top, (size.width as i32 - 40).max(0), height);
        let theme = brush.theme;
        DialogHeading::new(self.icon, self.title, &self.connection)
            .paint(brush, Self::heading(size));
        let mut top = 72;
        let mut index = 0;
        let mut controls = self.controls.borrow_mut();

        if let Some(challenge) = &self.challenge {
            let style = Style::new(13, 500);
            let area = row(top, 20);
            let lines = brush.text.wrap(challenge, style, area.width, 2).to_vec();

            for (line, text) in lines.iter().enumerate() {
                brush.label_left(text, style, area.offset(0, line as i32 * 20), theme.text2);
            }

            top += 48;
        }

        if let Some(edit) = &self.identity {
            let field = LabeledInput::new(row(top, 56), self.identity_label);
            field.paint_text(brush, edit, focused && !self.busy && self.focus == index);
            controls[index] = field.input();
            index += 1;
            top += FIELD_HEIGHT;
        }

        for secret in &self.fields {
            let field = LabeledInput::new(row(top, 56), &secret.label);
            field.paint_secret(
                brush,
                &secret.value,
                secret.echo,
                self.error.is_some(),
                focused && !self.busy && self.focus == index,
            );
            controls[index] = field.input();
            index += 1;
            top += FIELD_HEIGHT;
        }

        if let Some(remember) = self.remember {
            let option = row(top, 24);
            Checkbox::new(option, remember)
                .label("Remember password")
                .paint(
                    brush,
                    State {
                        focus: self.focus == index,
                        disabled: self.busy,
                        ..State::default()
                    },
                );
            controls[index] = option;
            top += 32;
        }

        if let Some(error) = self.error {
            FormNotice::Error(error).paint(brush, row(top, 24));
        }

        let mut actions = DialogActions::new("Connect")
            .enabled(self.complete())
            .focus(self.focus.checked_sub(self.cancel_index()));

        if self.busy {
            actions = actions.busy("Connecting…");
        }

        let [cancel, submit] = actions.paint(brush, row(top + 24, 36));
        controls[self.cancel_index()] = cancel;
        controls[self.cancel_index() + 1] = submit;
    }
}
