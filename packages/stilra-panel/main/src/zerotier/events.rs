use super::{Detail, State, input::Effect};
use crate::input::SurfaceKey;
use stilra_app::text_field;
use stilra_wlclient::{KeyEvent, PointerEvent};

impl State {
    pub(crate) fn zerotier_pointer(&mut self, key: SurfaceKey, event: PointerEvent) -> bool {
        let Some(screen) = self
            .screens
            .get_mut(key.output)
            .filter(|s| key.popup && s.detail == Some(Detail::ZeroTier))
        else {
            return false;
        };
        let at = self.seat.position();
        let Some(popup) = screen
            .popup
            .as_ref()
            .filter(|p| p.detail == Detail::ZeroTier)
        else {
            return true;
        };
        if popup.revealed_position(Some(at)).is_none()
            && matches!(event, PointerEvent::Button { pressed: true, .. })
        {
            screen.detail = None;
            return true;
        }
        let panel = &mut screen.zerotier;
        let effect = panel.view.pointer(at, event, &panel.data);
        if let Some(edit) = panel.view.edit()
            && let Some(text) = &mut self.field_text
        {
            text_field::pointer(edit, text, event);
        }
        self.zerotier_effect(key, effect);
        true
    }

    pub(crate) fn zerotier_key(&mut self, key: SurfaceKey, event: KeyEvent) -> bool {
        let Some(screen) = self
            .screens
            .get_mut(key.output)
            .filter(|s| s.detail == Some(Detail::ZeroTier))
        else {
            return false;
        };
        let panel = &mut screen.zerotier;
        if let Some(edit) = panel.view.edit()
            && let Some(clipboard) = &mut self.text_clipboard
            && clipboard.key(&self.text_queue, self.seat.serial(), edit, event, true)
        {
            screen.repaint_zerotier();
            return true;
        }
        let effect = panel.view.key(event, &panel.data);
        self.zerotier_effect(key, effect);
        true
    }

    fn zerotier_effect(&mut self, key: SurfaceKey, effect: Option<Effect>) {
        let Some(screen) = self.screens.get_mut(key.output) else {
            return;
        };
        match effect {
            Some(Effect::Close) => screen.detail = None,
            Some(Effect::Command(command)) => {
                self.zerotier.submit(&mut screen.zerotier.view, command)
            }
            Some(Effect::Copy(value)) => {
                let offered = self.text_clipboard.as_mut().is_some_and(|clipboard| {
                    clipboard.copy(&self.text_queue, self.seat.serial(), &value)
                });
                screen.zerotier.view.copied(offered);
            }
            None => {}
        }
        screen.repaint_zerotier();
    }
}

impl super::Panel {
    pub(crate) fn advance(&mut self, now: u64, focused: bool) -> (Option<u64>, bool) {
        let mut dirty = self.view.advance(now);
        let mut deadline = self.view.deadline();
        if let Some(edit) = self.view.edit() {
            let (caret, damage) = text_field::advance(edit, focused, now);
            dirty |= damage.is_some();
            deadline = deadline.into_iter().chain(caret).min();
        }
        (deadline, dirty)
    }
}
