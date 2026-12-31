use stilra_app::{text_field, wl::KeyEvent};
use stilra_sys::time::monotonic_ns;

use files_app_state::{App, Host};
use files_menu::bindings;

use super::{Focus, Target, browse::NetworkBrowseImpl, layout, sharing::SharingImpl};

pub trait NetworkInputImpl {
    fn network_key(&mut self, event: KeyEvent) -> bool;
    fn network_activate_focus(&mut self);
    fn network_action(&mut self, target: Target);
}

impl<D: Host> NetworkInputImpl for App<D> {
    fn network_key(&mut self, event: KeyEvent) -> bool {
        if !self.network.open() {
            return false;
        }

        if self.text_clipboard_key(event) {
            return true;
        }

        if self.network.active.sharing().is_some() {
            self.sharing_key(event);
            return true;
        }

        let Some(dialog) = self.network.active.browse_mut() else {
            return true;
        };
        let now = monotonic_ns();
        dialog.focus.key(now);
        let focus = dialog.focus();
        let browsing = dialog.authentication.is_none();

        match event.sym {
            bindings::ESC if browsing && dialog.enabled(Focus::Location) => {
                self.network_action(Target::Parent)
            }
            bindings::ESC => self.close_network(),
            bindings::TAB | bindings::ISO_LEFT_TAB => {
                let allowed = Focus::ALL.map(|focus| dialog.enabled(focus));
                dialog.focus.tab(
                    event.mods.reverse_tab(event.sym),
                    |index| allowed[index],
                    now,
                );
                if dialog.focus() == Focus::Entries {
                    dialog.focus_row(now);
                }
            }
            108 if event.mods.ctrl() && browsing => {
                if dialog.connecting() {
                    dialog.phase = super::Phase::Ready;
                    dialog.location = dialog.listing.clone();
                    self.cancel_network_request();
                }
                if let Some(dialog) = self.network.active.browse_mut() {
                    dialog.focus_address(now);
                }
            }
            stilra_app::keymap::F5 if browsing => self.network_action(Target::Refresh),
            114 if event.mods.ctrl() && browsing => self.network_action(Target::Refresh),
            bindings::LEFT | bindings::UP if event.mods.alt() && browsing => {
                self.network_action(Target::Parent);
            }
            bindings::BACKSPACE if focus == Focus::Entries => self.network_action(Target::Parent),
            bindings::DOWN if focus == Focus::Address && dialog.enabled(Focus::Entries) => {
                dialog.focus.goto(Focus::Entries as usize, now);
                dialog.step(0, now);
            }
            bindings::ENTER | 0xff8d => self.network_activate_focus(),
            0x20 if matches!(
                focus,
                Focus::Location | Focus::Refresh | Focus::Guest | Focus::Cancel | Focus::Open
            ) =>
            {
                self.network_activate_focus();
            }
            symbol if focus == Focus::Entries => {
                let page = layout::ROWS as isize;
                let delta = match symbol {
                    bindings::UP => -1,
                    bindings::DOWN => 1,
                    bindings::PAGE_UP => -page,
                    bindings::PAGE_DOWN => page,
                    bindings::HOME => isize::MIN,
                    bindings::END => isize::MAX,
                    _ => return true,
                };
                dialog.step(delta, now);
            }
            _ => {
                if let Some(field) = self.network.credential() {
                    text_field::key(field, event);
                } else if let Some(field) = self.network.text_edit() {
                    text_field::key(field, event);
                }
            }
        }

        self.invalidate();
        true
    }

    fn network_activate_focus(&mut self) {
        let Some(dialog) = self.network.active.browse() else {
            return;
        };

        if let Some(target) = dialog.activation() {
            self.network_action(target);
        }
    }

    fn network_action(&mut self, target: Target) {
        let Some(dialog) = self.network.active.browse_mut() else {
            return;
        };

        match target {
            Target::Cancel => self.close_network(),
            Target::Parent if dialog.enabled(Focus::Location) => {
                if let Some(location) = dialog.listing.parent() {
                    self.visit_network(location, false);
                }
            }
            Target::Refresh if dialog.enabled(Focus::Refresh) => {
                let location = dialog.listing.clone();
                let draft = std::mem::take(&mut dialog.address);
                self.visit_network(location, false);
                if let Some(dialog) = self.network.active.browse_mut() {
                    dialog.address = draft;
                }
            }
            Target::Guest if dialog.enabled(Focus::Guest) => {
                if let Some(auth) = &mut dialog.authentication {
                    auth.guest = !auth.guest;
                    if auth.challenge.is_some() {
                        dialog.error = None;
                    }
                    dialog.pointer = Default::default();
                }
            }
            Target::Entry(index) if dialog.enabled(Focus::Entries) => {
                if let Some(entry) = dialog.entries.get(index) {
                    let location = entry.location.clone();
                    self.visit_network(location, false);
                }
            }
            Target::Open => self.open_network_choice(),
            _ => {}
        }
    }
}
