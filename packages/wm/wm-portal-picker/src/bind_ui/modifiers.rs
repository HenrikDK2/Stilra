//! Required modifiers are captured with the key. Choose which additional
//! modifiers may be held without recording a different chord.
use super::{
    BindUi, DOWN, ESCAPE, Edit, Hit, ISO_LEFT_TAB, KP_ENTER, Key, RETURN, SPACE, TAB, UP, Zone,
};
use crate::trigger::{MAX_FIELD, MODIFIERS, Modifiers, Trigger};
use stilra_ui::{
    Brush, Rect,
    interact::{PointerHit, State},
    widgets::{Button, Checkbox, Kind, Modal},
};

pub(super) struct Editor {
    mods: Modifiers,
    key: String,
    focus: usize,
    modal: Option<Modal>,
}

impl BindUi {
    pub(crate) fn editing_modifiers(&self) -> bool {
        self.editor.is_some()
    }
    pub(super) fn open_modifiers(&mut self, row: usize) {
        let Some(&index) = self.matches.get(row) else {
            return;
        };
        let Some((mods, key)) = Modifiers::parse(&self.items[index].trigger) else {
            return;
        };
        self.row = row;
        self.zone = Zone::Rows;
        self.edit = Edit::None;
        self.feedback = Default::default();
        self.editor = Some(Editor {
            mods,
            key: key.into(),
            focus: 0,
            modal: None,
        });
    }

    pub(super) fn modifier_action(&mut self, index: usize) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        match index {
            0 => {
                editor.mods.any = !editor.mods.any;
                editor.mods.allowed = [false; 4];
            }
            1..=4 if editor.enabled(index) => editor.mods.allowed[index - 1] ^= true,
            5 | 6 => {
                let trigger = editor.mods.trigger(&editor.key);
                if index == 6 {
                    if trigger.len() > MAX_FIELD {
                        return;
                    }
                    self.set_trigger(trigger);
                }
                self.editor = None;
                self.feedback = Default::default();
            }
            _ => {}
        }
    }

    pub(super) fn modifier_key(&mut self, key: &Key) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let focus = editor.focus;
        match key.sym {
            ESCAPE => self.modifier_action(5),
            SPACE | RETURN | KP_ENTER => self.modifier_action(focus),
            UP | DOWN | TAB | ISO_LEFT_TAB => {
                let back = key.sym == UP
                    || key.sym == ISO_LEFT_TAB
                    || (key.sym == TAB && key.mods.shift());
                loop {
                    editor.focus = (editor.focus + if back { 6 } else { 1 }) % 7;
                    if editor.enabled(editor.focus) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
}

impl Editor {
    fn enabled(&self, i: usize) -> bool {
        match i {
            1..=4 => !self.mods.any && !self.mods.required[i - 1],
            6 => self.mods.trigger(&self.key).len() <= MAX_FIELD,
            _ => true,
        }
    }

    fn area(modal: Modal, i: usize) -> Rect {
        if i >= 5 {
            return modal.buttons()[i - 5];
        }
        let body = modal.content();
        Rect::new(body.x, body.y + 40 + i as i32 * 36, body.width, 32)
    }

    pub(super) fn hit(&self, x: i32, y: i32) -> PointerHit<Hit> {
        self.modal
            .and_then(|modal| {
                (0..7).find(|&i| self.enabled(i) && Self::area(modal, i).contains(x, y))
            })
            .map_or(PointerHit::None, |i| PointerHit::Action(Hit::Option(i)))
    }

    pub(super) fn paint(&mut self, brush: &mut Brush, backdrop: Rect) {
        let modal = Modal::new(backdrop, Modal::WIDTH, 1, 220);
        self.modal = Some(modal);
        modal.paint_card(brush);
        brush.label_left(
            "Allowed extra modifiers",
            Modal::TITLE,
            modal.title(),
            brush.theme.text1,
        );
        let body = modal.content();
        let trigger = Trigger::parse(&self.mods.trigger(&self.key));
        let preview = trigger
            .as_ref()
            .map_or("Shortcut too long", |t| &t.description);
        brush.label_left(
            preview,
            Modal::BODY,
            Rect { height: 32, ..body },
            brush.theme.text2,
        );
        for i in 0..7 {
            let state = State {
                focus: i == self.focus,
                disabled: !self.enabled(i),
                ..State::default()
            };
            let area = Self::area(modal, i);
            match i {
                0 => Checkbox::new(area, self.mods.any)
                    .label("Allow any additional modifiers")
                    .paint(brush, state),
                1..=4 => {
                    let label = MODIFIERS[i - 1].2;
                    let required = self.mods.required[i - 1];
                    let text = if required {
                        format!("{label} (required)")
                    } else {
                        label.to_owned()
                    };
                    Checkbox::new(area, required || self.mods.any || self.mods.allowed[i - 1])
                        .label(&text)
                        .paint(brush, state)
                }
                _ => Button::new(area, if i == 5 { "Cancel" } else { "Apply" })
                    .kind(if i == 5 {
                        Kind::Secondary
                    } else {
                        Kind::Primary
                    })
                    .paint(brush, state),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind::{BindItem, BindOutcome, BindRequest};

    #[test]
    fn editor_preserves_required_modifiers_and_cancellation() {
        let mut ui = BindUi::new(BindRequest {
            ticket: 1,
            app_id: "voice".into(),
            focus_available: false,
            manage: true,
            items: vec![BindItem {
                id: "talk".into(),
                description: "Talk".into(),
                trigger: "CTRL+BTN_SIDE".into(),
                conflict: false,
            }],
        });
        ui.open_modifiers(0);
        ui.modifier_action(1); // Required Ctrl cannot be toggled off here.
        ui.modifier_action(3); // Allow Shift.
        ui.modifier_action(6);
        assert_eq!(ui.items[0].trigger, "CTRL+?SHIFT+BTN_SIDE");
        ui.open_modifiers(0);
        ui.modifier_action(0);
        ui.modifier_action(5);
        assert_eq!(ui.items[0].trigger, "CTRL+?SHIFT+BTN_SIDE");
        ui.open_modifiers(0);
        ui.modifier_action(0);
        ui.modifier_action(6);
        let BindOutcome::Allow { triggers, .. } = ui.allow() else {
            panic!()
        };
        assert_eq!(triggers, [("talk".into(), "CTRL+ANY+BTN_SIDE".into())]);
        ui.open_modifiers(0);
        ui.modifier_action(0);
        ui.modifier_action(6);
        assert_eq!(ui.items[0].trigger, "CTRL+BTN_SIDE");
    }
}
