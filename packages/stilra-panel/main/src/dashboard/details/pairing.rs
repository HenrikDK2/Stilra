//! Bluetooth pairing prompts inside the detail card list.

use super::{Action, Prompt, Row};
use crate::{render::screen::Screen, status::services::Services};
use panel_system::bluetooth::{DeviceAction, PairingPrompt};

impl Screen {
    pub(super) fn refresh_pairing(&mut self, services: &Services, rows: &[Row]) -> Option<usize> {
        let wanted = services
            .system
            .pairing_prompt()
            .and_then(|(path, serial, kind)| {
                let index = rows.iter().position(|row| {
                    matches!(&row.action,
                Some(Action::Bluetooth(device, DeviceAction::Pair)) if device == path)
                })?;

                Some((index, Prompt::Bluetooth(serial, kind)))
            });

        if let Some((index, prompt)) = wanted {
            if self
                .options
                .reply
                .as_ref()
                .is_none_or(|(current, _)| *current != prompt)
            {
                self.options.reply =
                    Some((prompt, stilra_app::text_field::Credential::field(4096)));
                self.damage_detail();
            }

            return Some(index);
        } else if matches!(self.options.reply, Some((Prompt::Bluetooth(..), _))) {
            self.options.reply = None;
            self.damage_detail();
        }

        None
    }

    /// The Bluetooth section is left: nobody sees what a scan would still find.
    pub fn end_bluetooth_scan(&mut self) {
        use crate::{
            dashboard::details::Action,
            dashboard::drawer::{Command, View},
            dashboard::popup::Control,
        };

        if self.drawer == Some(View::Section(Control::Bluetooth)) {
            self.commands
                .push(Command::Choose(Action::Discovery(false)));
        }
    }

    pub fn answer_pairing(&mut self, accept: bool) {
        let Some((Prompt::Bluetooth(serial, kind), text)) = &self.options.reply else {
            return;
        };

        let text = text.value();

        if accept
            && match kind {
                PairingPrompt::Confirm(_) => false,
                PairingPrompt::DisplayPasskey(_) => true,
                PairingPrompt::Pin => text.is_empty() || text.len() > 16 || !text.is_ascii(),
                PairingPrompt::Passkey => {
                    text.is_empty()
                        || text.len() > 6
                        || !text.bytes().all(|byte| byte.is_ascii_digit())
                }
            }
        {
            return;
        }

        self.commands
            .push(crate::dashboard::drawer::Command::Pairing(
                *serial,
                accept.then(|| text.to_owned()),
            ));
        self.options.reply = None;
        self.damage_detail();
    }
}
