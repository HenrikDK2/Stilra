//! Hover-opened tray submenus: the widget decides, the pages follow.

use super::{Screen, State};
use stilra_ui::widgets::{HoverClock, OpenSubmenu, SubmenuIntent};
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

        let over = menu.hovered_page;

        for index in 0..menu.parent_pages.len() {
            let area = menu
                .parent_pages
                .get(index + 1)
                .map_or(menu.bounds, |next| next.bounds);
            let page = &mut menu.parent_pages[index];
            let open = OpenSubmenu {
                row: page.anchor,
                area,
            };

            let at = position.filter(|_| over == Some(index));
            page.view.submenu_hover(
                clock,
                at,
                page.rows.len(),
                |row| page.rows[row].popup(),
                Some(open),
            );
        }

        let at = position.filter(|_| over.is_none());
        menu.view.submenu_hover(
            clock,
            at,
            menu.rows.len(),
            |row| menu.rows[row].popup(),
            None,
        );
    }

    /// Apply a due hover decision and return the next deadline.
    fn menu_submenu_due(&mut self, now: u64) -> Option<u64> {
        let menu = self.app_menu.as_mut()?;
        let due = menu
            .parent_pages
            .iter_mut()
            .enumerate()
            .find_map(|(index, page)| Some((Some(index), page.view.submenu_due(now)?)))
            .or_else(|| Some((None, menu.view.submenu_due(now)?)));

        if let Some((page, intent)) = due {
            let last = menu.parent_pages.len().checked_sub(1);

            match intent {
                SubmenuIntent::Open(row) => {
                    menu.hovered_page = page;
                    self.run_menu_row(row);
                }
                SubmenuIntent::Close if page == last => {
                    if let Some((id, _)) = menu.tray {
                        menu.opening = None;
                        self.tray_commands.push(crate::tray::Command::Menu(
                            crate::tray::MenuAction::Page(id, None),
                        ));
                    }
                }
                SubmenuIntent::Close => {}
            }

            if let Some(popup) = &mut self.popup {
                popup.dirty = true;
            }
        }

        let menu = self.app_menu.as_ref()?;

        menu.parent_pages
            .iter()
            .filter_map(|page| page.view.submenu_deadline())
            .chain(menu.view.submenu_deadline())
            .min()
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
