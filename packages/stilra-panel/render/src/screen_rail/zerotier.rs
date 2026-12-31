use crate::Screen;
use panel_dashboard::{Control, Detail, details::Prompt, drawer::Command};
use panel_rail_tray::widgets::Kind;
use panel_zerotier_ui::Service as ZeroTierService;
use std::rc::Rc;
use stilra_input::keys::{KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER};
use stilra_wlclient::KeyEvent;

impl Screen {
    pub fn sync_zerotier(&mut self, service: &ZeroTierService) {
        if !Rc::ptr_eq(&self.zerotier.data, service.current()) {
            self.zerotier.view.refresh(service.current());
            self.zerotier.data = service.current().clone();
            if !service.current().visible {
                if self.detail == Some(Detail::ZeroTier) {
                    self.detail = None;
                }
                if self.after_drawer == Some(Detail::ZeroTier) {
                    self.after_drawer = None;
                }
            }
            self.repaint_zerotier();
        }
        self.apply_zerotier();
    }

    pub fn apply_zerotier(&mut self) {
        let Some(rail) = &mut self.rail else {
            return;
        };
        let index = rail.zerotier_index();
        let kind = if self.zerotier.data.visible {
            Kind::ZeroTier {
                running: self.zerotier.data.health.running(),
                open: self.detail == Some(Detail::ZeroTier),
            }
        } else {
            Kind::Hidden
        };
        let previous = rail.widgets[index].kind;
        if previous == kind {
            return;
        }
        rail.widgets[index].kind = kind;
        self.dirty[index + 1] = true;
        if kind == Kind::Hidden {
            rail.forget_pointer(index);
            rail.focus.forget(index);
        }
        if (previous == Kind::Hidden) != (kind == Kind::Hidden)
            && let Some(damage) = rail.layout_indicators()
        {
            self.damage_indicators(damage);
        }
    }

    pub fn repaint_zerotier(&mut self) {
        if let Some(popup) = &mut self.popup
            && popup.detail == Detail::ZeroTier
        {
            popup.dirty = true;
        }
    }

    pub fn toggle_zerotier(&mut self) {
        if self.after_drawer == Some(Detail::ZeroTier) {
            self.after_drawer = None;
        } else if self.detail == Some(Detail::ZeroTier) {
            self.detail = None;
        } else {
            self.zerotier.view = Default::default();
            self.tip_hovered(None);
            if self.drawer.is_some() {
                self.close_drawer();
                self.after_drawer = Some(Detail::ZeroTier);
            } else {
                self.detail = Some(Detail::ZeroTier);
            }
        }
    }

    pub fn reply_key(&mut self, event: KeyEvent) {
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

    /// The control of the rail status icon under the pointer.
    pub fn hovered_control(&self) -> Option<Control> {
        let rail = self.rail.as_ref()?;
        let widget = rail.widgets.get(rail.pointer.hovered()?)?;

        match widget.kind {
            Kind::Status(indicator) => Control::from_icon(indicator.icon),
            _ => None,
        }
    }
}
