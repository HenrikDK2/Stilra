//! Hover-opened tray submenus: the widget decides, the pages follow.

use super::AppMenu;
use crate::tray::{Command, MenuAction};
use stilra_ui::widgets::{HoverClock, SubmenuIntent};
use stilra_wlclient::monotonic_ns;

/// Result of checking whether a submenu hover decision is due.
pub enum SubmenuDue {
    None,
    OpenRow(usize),
    Closed,
}

impl AppMenu {
    /// Feed the pointer position over the menu pages to their submenu hover.
    pub fn track_submenu(&mut self, position: Option<(i32, i32)>) {
        let clock = HoverClock {
            now: monotonic_ns(),
            time_scale: stilra_os_api::time::scale(),
        };

        let (stack, rows) = self.split();
        stack.track_submenu(clock, position, &rows);
    }

    /// Apply a due hover decision; returns what the host should run and whether the popup is dirty.
    pub fn submenu_due(&mut self, now: u64, tray_commands: &mut Vec<Command>) -> SubmenuDue {
        let Some((page, intent)) = self.stack.submenu_due(now) else {
            return SubmenuDue::None;
        };

        let last = self.stack.parents().checked_sub(1);
        match intent {
            SubmenuIntent::Open(row) => {
                self.stack.hover_page(page);
                SubmenuDue::OpenRow(row)
            }
            SubmenuIntent::Close if page == last => {
                if let Some((id, _)) = self.tray {
                    self.stack.opening = None;
                    tray_commands.push(Command::Menu(MenuAction::Page(id, None)));
                }
                SubmenuDue::Closed
            }
            SubmenuIntent::Close => SubmenuDue::Closed,
        }
    }

    #[inline]
    pub fn submenu_deadline(&self) -> Option<u64> {
        self.stack.submenu_deadline()
    }
}
