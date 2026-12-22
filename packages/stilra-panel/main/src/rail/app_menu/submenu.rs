//! Hover-opened tray submenus: the widget decides, the pages follow.

use super::{Screen, State};
use stilra_ui::widgets::{HoverClock, SubmenuIntent};
use stilra_wlclient::monotonic_ns;

impl Screen {
    /// Feed the pointer position over the menu pages to their submenu hover.
    pub(super) fn track_menu_submenu(&mut self, position: Option<(i32, i32)>) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        let clock = HoverClock {
            now: monotonic_ns(),
            time_scale: stilra_os::time::scale(),
        };

        let (stack, rows) = menu.split();
        stack.track_submenu(clock, position, &rows);
    }

    /// Apply a due hover decision and return the next deadline.
    fn menu_submenu_due(&mut self, now: u64) -> Option<u64> {
        let menu = self.app_menu.as_mut()?;

        if let Some((page, intent)) = menu.stack.submenu_due(now) {
            let last = menu.stack.parents().checked_sub(1);

            match intent {
                SubmenuIntent::Open(row) => {
                    menu.stack.hover_page(page);
                    self.run_menu_row(row);
                }
                SubmenuIntent::Close if page == last => {
                    if let Some((id, _)) = menu.tray {
                        menu.stack.opening = None;
                        self.tray.commands.push(crate::rail::tray::Command::Menu(
                            crate::rail::tray::MenuAction::Page(id, None),
                        ));
                    }
                }
                SubmenuIntent::Close => {}
            }

            if let Some(popup) = &mut self.popup {
                popup.dirty = true;
            }
        }

        self.app_menu.as_ref()?.stack.submenu_deadline()
    }
}

impl State {
    /// Runs hover decisions that came due; returns the earliest pending one.
    pub fn menu_submenu_deadline(&mut self, now: u64) -> Option<u64> {
        self.screens
            .iter_mut()
            .filter_map(|(_, screen)| screen.menu_submenu_due(now))
            .min()
    }
}
