use super::*;
impl crate::Screen {
    pub(super) fn reply_key(&mut self, event: KeyEvent) {
        let key = event.key;

        if matches!(self.options.reply, Some((Prompt::Bluetooth(..), _)))
            && matches!(key, KEY_ESC | KEY_ENTER | KEY_KEYPAD_ENTER)
        {
            self.answer_pairing(key != KEY_ESC);
            return;
        }

        let Some((_, entry)) = &mut self.options.reply else {
            return;
        };

        match key {
            KEY_ESC | KEY_ENTER | KEY_KEYPAD_ENTER => {
                return self.answer_reply(key != KEY_ESC);
            }
            _ if stilra_app::text_field::key(entry, event) => {}
            _ => return,
        }

        self.damage_detail();
    }

    pub fn answer_reply(&mut self, submit: bool) {
        use crate::dashboard::drawer::Command;

        if submit
            && self
                .options
                .reply
                .as_ref()
                .is_some_and(|(_, edit)| edit.is_empty())
        {
            return;
        }

        if let Some((prompt, edit)) = self.options.reply.take()
            && submit
        {
            let message = edit.value().to_owned();
            self.commands.push(match prompt {
                Prompt::Reply(id) => Command::Reply(id, message),
                Prompt::Password(path) => Command::Connect(path, message),
                Prompt::Bluetooth(..) => unreachable!("answer_pairing answers these"),
            });
        }

        self.options.index_history();
        self.damage_detail();
    }
}
