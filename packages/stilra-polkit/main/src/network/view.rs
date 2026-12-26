use super::{Dialog, FIELD_HEIGHT};
use stilra_app::{Size, overlay::PointerPaint};
use stilra_ui::{
    Brush, Rect,
    interact::{PointerHit, State},
    text::Style,
    widgets::{
        Checkbox, CredentialDialog, DialogActions, DialogHeading, FormNotice, LabeledInput, Modal,
    },
};

impl Dialog {
    pub(super) fn complete(&self) -> bool {
        self.identity
            .as_ref()
            .is_none_or(|edit| !edit.value().is_empty())
            && (self.empty_policy == super::EmptyPolicy::AllowEmpty
                || self.fields.iter().all(|field| !field.value.is_empty()))
    }

    pub(super) fn hit(&self, _: &Size, x: f64, y: f64) -> PointerHit<usize> {
        let controls = self.controls.borrow();
        let index = controls
            .iter()
            .position(|rect| rect.contains(x as i32, y as i32));
        let cancel = self.cancel_index();

        match index {
            Some(index) if index == cancel => PointerHit::Action(index),
            Some(index) if !self.busy && index < self.edit_count() => PointerHit::Text,
            Some(index) if !self.busy && (index < cancel || self.complete()) => {
                PointerHit::Action(index)
            }
            _ => PointerHit::None,
        }
    }

    pub(super) fn heading(size: Size) -> Rect {
        let inset = Modal::INSET;

        Rect::new(inset, inset, (size.width as i32 - 2 * inset).max(0), 44)
    }

    pub(super) fn size(&self) -> Size {
        // Inset, heading, field rows, the action gap, actions and the inset again.
        let height = 156
            + FIELD_HEIGHT * self.edit_count() as i32
            + 48 * i32::from(self.challenge.is_some())
            + 32 * i32::from(self.remember.is_some())
            + 32 * i32::from(self.reserve_error);

        Size::new(crate::view::WIDTH, height as u32)
    }

    pub(super) fn paint(
        &self,
        brush: &mut Brush,
        size: Size,
        focused: bool,
        pointer: PointerPaint<'_>,
    ) {
        let panel = CredentialDialog::new(
            Rect::new(0, 0, size.width as i32, size.height as i32),
            size.height as i32,
        );
        panel.paint(brush);
        let row = |top, height| panel.row(top, height);
        let theme = brush.theme;
        DialogHeading::new(self.icon, self.title, &self.connection)
            .paint(brush, Self::heading(size));
        let mut top = 76;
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
            CredentialDialog::hover(brush, option, 5, pointer.amount(index));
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
            let lines = brush
                .text
                .wrap(
                    error,
                    Modal::BODY,
                    row(top, 24).width,
                    if self.reserve_error { 2 } else { 1 },
                )
                .to_vec();
            for (index, line) in lines.iter().enumerate() {
                FormNotice::Error(line).paint(brush, row(top + index as i32 * 24, 24));
            }
        }

        let mut actions = DialogActions::new(&self.submit)
            .enabled(self.complete())
            .focus(self.focus.checked_sub(self.cancel_index()))
            .pointer_tint([
                pointer.amount(self.cancel_index()),
                pointer.amount(self.cancel_index() + 1),
            ]);

        if self.busy {
            actions = actions.busy("Connecting…");
        }

        let action_top = size.height as i32 - Modal::INSET - Modal::ACTIONS;
        let [cancel, submit] = actions.paint(brush, row(action_top, Modal::ACTIONS));
        controls[self.cancel_index()] = cancel;
        controls[self.cancel_index() + 1] = submit;
    }
}

#[test]
fn reserved_error_space_keeps_the_same_footer_inset() {
    use stilra_ui::{Painter, Shapes, Text, Theme, interact::PointerFeedback};
    for labels in [&["Password"][..], &["Password", "Confirm password"][..]] {
        let mut dialog = Dialog::plain(
            "Title",
            String::new(),
            Some("A long translated challenge ".repeat(5)),
            labels,
            "Continue".into(),
        );
        dialog.reject("Les mots de passe ne correspondent pas.");
        let size = dialog.size();
        let mut pixels = vec![0; size.area()];
        let mut shapes = Shapes::default();
        let mut text = Text::hermetic();
        let mut painter = Painter::new(
            &mut pixels,
            (size.width as i32, size.height as i32),
            1,
            &mut shapes,
        );
        dialog.paint(
            &mut painter.widgets(&mut text, &Theme::default()),
            size,
            true,
            PointerPaint::new(&PointerFeedback::default(), 0),
        );
        let controls = dialog.controls.borrow();
        let cancel = controls[dialog.cancel_index()];
        assert_eq!(size.height as i32 - cancel.bottom(), Modal::INSET);
        assert!(
            cancel.y - controls[labels.len() - 1].bottom()
                >= if labels.len() > 1 { 56 } else { 24 }
        );
    }
}
