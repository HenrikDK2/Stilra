use stilra_app::{text_field, wl::KeyEvent};
use stilra_sys::time::monotonic_ns;

use super::{App, Dialog, Focus, Target, layout::Geometry};
use crate::app::bindings;

impl App {
    pub(in crate::app) fn network_key(&mut self, event: KeyEvent) -> bool {
        if !self.network.open() {
            return false;
        }

        if self.text_clipboard_key(event) {
            return true;
        }

        if self.network.sharing.is_some() {
            self.sharing_key(event);
            return true;
        }

        let dialog = self.network.dialog.as_mut().expect("network dialog");
        let now = monotonic_ns();
        dialog.focus.key(now);
        let focus = dialog.focus();
        let browsing = dialog.authentication.is_none();

        match event.sym {
            bindings::ESC => self.close_network(),
            bindings::TAB | 0xfe20 => {
                let allowed = Focus::ALL.map(|focus| dialog.enabled(focus));
                dialog.focus.tab(
                    event.mods.shift() || event.sym == 0xfe20,
                    |index| allowed[index],
                    now,
                );
                if dialog.focus() == Focus::Entries {
                    dialog.step(0, now);
                }
            }
            108 if event.mods.ctrl() && browsing => {
                self.network_action(Target::Manual);
            }
            stilra_app::keymap::F5 if browsing => self.network_action(Target::Refresh),
            114 if event.mods.ctrl() && browsing => self.network_action(Target::Refresh),
            bindings::LEFT | bindings::UP if event.mods.alt() && browsing => {
                self.network_action(Target::Parent);
            }
            bindings::BACKSPACE if focus == Focus::Entries => self.network_action(Target::Parent),
            bindings::ENTER => self.network_activate_focus(),
            0x20 if matches!(
                focus,
                Focus::Location
                    | Focus::Refresh
                    | Focus::Manual
                    | Focus::Guest
                    | Focus::Cancel
                    | Focus::Open
            ) =>
            {
                self.network_activate_focus();
            }
            symbol if focus == Focus::Location && !dialog.manual => {
                let delta = match symbol {
                    bindings::LEFT => -1,
                    bindings::RIGHT => 1,
                    bindings::HOME => isize::MIN,
                    bindings::END => isize::MAX,
                    _ => 0,
                };
                dialog.navigation.step(&dialog.location, delta);
            }
            symbol if focus == Focus::Entries => {
                let page = Geometry::for_dialog(self.layout.full, dialog).rows as isize;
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
        let Some(dialog) = &self.network.dialog else {
            return;
        };

        if let Some(target) = dialog.activation() {
            self.network_action(target);
        }
    }

    pub(super) fn network_action(&mut self, target: Target) {
        let Some(dialog) = &mut self.network.dialog else {
            return;
        };

        match target {
            Target::Cancel => self.close_network(),
            Target::Manual if dialog.authentication.is_none() => {
                let interrupt = !dialog.manual && dialog.phase == super::Phase::Connecting;
                dialog.enter_manual(monotonic_ns());
                if interrupt {
                    // A pending mount must never open over the address form.
                    self.cancel_network_request();
                }
            }
            Target::Parent if dialog.phase == super::Phase::Direct => {}
            Target::Parent if dialog.manual => {
                dialog.leave_manual(monotonic_ns());
                if dialog.phase == super::Phase::Connecting {
                    let location = dialog.server();
                    self.visit_network(location, false);
                } else {
                    self.layout_network();
                }
            }
            Target::Parent if dialog.authentication.is_none() => {
                if let Some(location) = dialog.location.parent() {
                    self.visit_network(location, false);
                }
            }
            Target::Location(index) if dialog.enabled(Focus::Location) => {
                if let Some(location) = dialog
                    .navigation
                    .destination(index, &dialog.location)
                    .cloned()
                {
                    self.visit_network(location, false);
                }
            }
            Target::Refresh if dialog.enabled(Focus::Refresh) => {
                let location = dialog.location.clone();
                self.visit_network(location, false);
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

impl Dialog {
    pub(super) fn activation(&self) -> Option<Target> {
        match self.focus() {
            Focus::Manual => Some(Target::Manual),
            Focus::Location if self.manual => Some(Target::Parent),
            Focus::Location => self
                .navigation
                .selected(&self.location)
                .map(Target::Location),
            Focus::Entries => self.selected.map(Target::Entry),
            Focus::Refresh => Some(Target::Refresh),
            Focus::Guest => Some(Target::Guest),
            Focus::Cancel => Some(Target::Cancel),
            _ => Some(Target::Open),
        }
    }

    pub(super) fn step(&mut self, delta: isize, now: u64) {
        if self.enabled(Focus::Entries) {
            let last = self.entries.len() - 1;
            let index = match self.selected {
                Some(index) => index.saturating_add_signed(delta).min(last),
                None if delta == isize::MAX => last,
                None => 0,
            };
            self.selected = Some(index);
            self.scroll.reveal(index, now);
        }
    }
}
