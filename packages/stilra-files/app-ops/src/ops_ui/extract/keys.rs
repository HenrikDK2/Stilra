//! Keyboard handling of the extract destination dialog.

use stilra_app::wl::KeyEvent;
use stilra_sys::time::monotonic_ns;

use files_app_state::{App, Host};
use files_menu::bindings;

use super::{ExtractImpl, folder::ExtractFolderImpl};
use crate::ops_ui::OpsUiImpl;

pub trait ExtractKeysImpl {
    fn extract_key(&mut self, event: KeyEvent) -> bool;
}

impl<D: Host> ExtractKeysImpl for App<D> {
    fn extract_key(&mut self, event: KeyEvent) -> bool {
        if self.ops.picking_folder() && !self.ops.overlays_list() {
            return match event.sym {
                bindings::ESC => self.finish_folder_pick(false),
                bindings::ENTER if event.mods.ctrl() => self.finish_folder_pick(true),
                _ => false,
            };
        }

        let Some(edit) = self.ops.archive.edit.as_mut() else {
            return false;
        };
        let now = monotonic_ns();
        let stop = edit.focus.stop();

        match event.sym {
            bindings::ESC => self.edit_decision(0),
            bindings::TAB | bindings::ISO_LEFT_TAB => {
                edit.focus
                    .tab(event.mods.reverse_tab(event.sym), |_| true, now)
            }
            bindings::ENTER | 0x20 if stop > 0 => self.edit_decision(stop - 1),
            bindings::ENTER => self.edit_decision(2),
            _ if stop > 0 => edit.focus.key(now),
            _ => {
                edit.focus.key(now);
                stilra_app::text_field::key(&mut edit.name, event);
            }
        }

        self.operation_damage();

        true
    }
}
