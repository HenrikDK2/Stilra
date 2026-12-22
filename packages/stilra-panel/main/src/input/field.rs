use super::{State, SurfaceKey};
use crate::{config::Config, dashboard::details::Prompt};
use stilra_app::Runtime;
use stilra_app::text_field::{Clipboard, ClipboardClient, Paste};
use stilra_wlclient::{KeyEvent, PointerEvent};

stilra_app::delegate_text_clipboard!(State);

impl ClipboardClient for State {
    fn text_clipboard(&mut self) -> Option<&mut Clipboard> {
        self.text_clipboard.as_mut()
    }

    fn text_paste(&mut self, paste: Paste) {
        if let Some(key) = self.seat.keyboard_focus()
            && let Some(screen) = self.screens.get_mut(key.output)
            && screen.detail == Some(crate::dashboard::popup::Detail::ZeroTier)
        {
            if let Some(edit) = screen.zerotier.view.edit()
                && paste.apply(edit)
            {
                screen.repaint_zerotier();
            }
            return;
        }
        if let Some(focus) = self.seat.keyboard_focus().filter(|key| !key.popup)
            && let Some(screen) = self.screens.get_mut(focus.output)
            && let Some((prompt, edit)) = &mut screen.options.reply
            && editable(prompt)
            && paste.apply(edit)
        {
            screen.damage_detail();
        }
    }
}

pub(super) fn editable(prompt: &Prompt) -> bool {
    use panel_system::bluetooth::PairingPrompt;
    !matches!(
        prompt,
        Prompt::Bluetooth(
            _,
            PairingPrompt::Confirm(_) | PairingPrompt::DisplayPasskey(_)
        )
    )
}

impl State {
    pub(crate) fn setup_reply_field(
        &mut self,
        runtime: &mut Runtime<'_, Self>,
        config: &Config,
    ) -> crate::Result<()> {
        if let Some(clipboard) = &self.text_clipboard {
            clipboard.watch(runtime)?;
        }

        self.field_text = Some(stilra_ui::Text::new(&config.font, &config.mono));
        Ok(())
    }

    pub(super) fn field_pointer(&mut self, key: SurfaceKey, event: PointerEvent) -> bool {
        if !key.popup
            && let Some(text) = &mut self.field_text
            && let Some(screen) = self.screens.get_mut(key.output)
            && let Some((prompt, edit)) = &mut screen.options.reply
            && editable(prompt)
            && stilra_app::text_field::pointer(edit, text, event)
        {
            screen.hover_drawer(None);
            screen.hover_card(None);
            screen.hover_rail(None);
            screen.damage_detail();
            return true;
        }

        false
    }

    pub(super) fn field_clipboard_key(&mut self, key: SurfaceKey, event: KeyEvent) -> bool {
        if key.popup {
            return false;
        }

        let Some(screen) = self.screens.get_mut(key.output) else {
            return false;
        };

        if let Some((prompt, edit)) = &mut screen.options.reply
            && editable(prompt)
            && let Some(clipboard) = &mut self.text_clipboard
            && clipboard.key(
                &self.text_queue,
                self.seat.serial(),
                edit,
                event,
                matches!(prompt, Prompt::Reply(_)),
            )
        {
            screen.damage_detail();
            return true;
        }

        false
    }

    pub fn reply_caret_deadline(&mut self, monotonic_now_ns: u64) -> Option<u64> {
        let focused = self.seat.keyboard_focus().filter(|key| !key.popup)?.output;
        let screen = self.screens.get_mut(focused)?;
        let (prompt, edit) = screen.options.reply.as_mut()?;

        if !editable(prompt) {
            return None;
        }

        let (monotonic_deadline_ns, damage) =
            stilra_app::text_field::advance(edit, true, monotonic_now_ns);

        if !screen.options.reply_focused {
            screen.options.reply_focused = true;
            screen.damage_detail();
        } else if let Some(rect) = damage {
            screen.damage_field_caret(rect);
        }

        monotonic_deadline_ns
    }
}
