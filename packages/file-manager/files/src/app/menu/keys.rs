//! Keys while a menu is open: the parent, or the submenu that has keyboard focus.

use stilra_app::{ui::widgets::MenuAction, wl::KeyEvent};

use super::{super::App, MenuKind};

impl App {
    /// Route a key to the open menu; returns whether a menu took it.
    pub(in crate::app) fn menu_key(&mut self, event: KeyEvent) -> bool {
        let hidden = self.settings.hidden;

        if let Some(root) = self.menu.as_mut() {
            if root.child.is_some() && !root.focus_child && event.key == 106 {
                root.focus_child = true;
                root.reveal_child(true, hidden);
                return true;
            }

            // A submenu opened by hover has no keyboard focus. Any key but Right, Enter or
            // Space dismisses it, and Left or Escape stop there.
            if root.child.is_some() && !root.focus_child && !matches!(event.key, 106 | 28 | 57) {
                root.child = None;
                root.open = None;
                root.damage.add(root.area);
                self.trace.emit(format_args!("files-submenu-close"));

                if matches!(event.key, 1 | 105) {
                    return true;
                }
            }

            let focus_child = root.focus_child;

            let menu = match root.child.as_deref_mut() {
                Some(child) if focus_child => child,
                _ => root,
            };

            let action = if event.key == 105
                && matches!(
                    menu.data.kind,
                    MenuKind::Applications | MenuKind::Editors | MenuKind::Sort
                ) {
                MenuAction::Close
            } else {
                menu.key(event, self.settings.hidden)
            };
            menu.damage.add(menu.area);
            let token = menu.token;
            self.menu_action(token, action);
            return true;
        }

        false
    }
}
