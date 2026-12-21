//! Keyboard and pointer input of the network secret dialog.

use super::{Action, Dialog};
use stilra_app::{overlay::Input, text_field};
use stilra_input::keys::{KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_SPACE, KEY_TAB};
use stilra_wlclient::{BUTTON_LEFT, PointerEvent};

impl Dialog {
    fn activate(&mut self, enter: bool) {
        let cancel = self.cancel_index();

        if self.focus == cancel {
            self.action = Action::Cancel;
            return;
        }

        if self.busy {
            return;
        }

        if self.focus == self.edit_count()
            && let Some(remember) = &mut self.remember
        {
            *remember = !*remember;
            self.dirty = true;
        } else if (enter || self.focus > cancel) && self.complete() {
            self.action = Action::Submit;
        }
    }

    pub(super) fn input(&mut self, input: Input) {
        if self.action != Action::Edit {
            return;
        }

        match input {
            Input::Key(key) => match key.key {
                KEY_ESC => self.action = Action::Cancel,
                KEY_TAB => {
                    let count = self.cancel_index() + 2;
                    self.set_focus(
                        (self.focus + if key.mods.shift() { count - 1 } else { 1 }) % count,
                    );
                }
                KEY_ENTER | KEY_KEYPAD_ENTER if !key.repeated => self.activate(true),
                KEY_SPACE if self.focus >= self.edit_count() && !key.repeated => {
                    self.activate(false);
                }
                _ if !self.busy && self.focus < self.edit_count() => self.edit(key),
                _ => {}
            },
            Input::Pointer(PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            }) => {
                let hit = self
                    .controls
                    .borrow()
                    .iter()
                    .position(|rect| rect.contains(x as i32, y as i32));

                if let Some(index) = hit {
                    self.set_focus(index);
                    self.activate(false);
                }
            }
            _ => {}
        }
    }

    fn edit(&mut self, key: stilra_wlclient::KeyEvent) {
        if let Some((edit, _)) = self.focused_edit()
            && text_field::key(edit, key)
        {
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{EmptyPolicy, SecretField};
    use super::*;
    use stilra_app::text_field::Credential;
    use stilra_wlclient::{KeyEvent, KeyMods};

    fn dialog() -> Dialog {
        Dialog {
            title: "",
            submit: String::new(),
            reserve_error: false,
            empty_policy: EmptyPolicy::RequireNonEmpty,
            connection: String::new(),
            challenge: None,
            icon: stilra_ui::IconKind::Vpn,
            identity: None,
            identity_label: "",
            fields: vec![SecretField {
                label: String::new(),
                echo: false,
                value: Credential::field(64),
            }],
            remember: Some(true),
            busy: false,
            error: None,
            action: Action::Edit,
            dirty: false,
            focus: 0,
            controls: Default::default(),
        }
    }

    #[test]
    fn space_types_in_a_field_and_presses_every_other_control() {
        let press = |dialog: &mut Dialog| {
            dialog.input(Input::Key(KeyEvent {
                key: KEY_SPACE,
                sym: 0x20,
                text: Some(' '),
                mods: KeyMods::NONE,
                repeated: false,
            }));
        };

        let mut dialog = dialog();
        press(&mut dialog);
        assert!(dialog.action == Action::Edit && !dialog.fields[0].value.is_empty());
        dialog.set_focus(1);
        press(&mut dialog);
        assert_eq!(dialog.remember, Some(false));
        dialog.set_focus(3);
        press(&mut dialog);
        assert!(dialog.action == Action::Submit);

        dialog.action = Action::Edit;
        dialog.set_focus(2);
        press(&mut dialog);
        assert!(dialog.action == Action::Cancel);
    }
}
