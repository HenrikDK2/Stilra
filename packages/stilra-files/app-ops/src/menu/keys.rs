//! Keys while a menu is open: the parent, or the submenu that has keyboard focus.

use stilra_app::{ui::widgets::MenuAction, wl::KeyEvent};

use files_app_state::{App, Host};

use super::MenuKind;

/// Keys an open submenu survives while the parent has the keyboard: Right, Enter and Space open it.
fn opens_submenu(key: u32) -> bool {
    matches!(key, 106 | 28 | 96 | 57)
}

pub trait MenuKeysImpl {
    fn menu_key(&mut self, event: KeyEvent) -> bool;
}

impl<D: Host> MenuKeysImpl for App<D> {
    /// Route a key to the open menu; returns whether a menu took it.
    fn menu_key(&mut self, event: KeyEvent) -> bool {
        let hidden = self.settings.hidden;

        if let Some(root) = self.menu.as_mut() {
            if root.child.is_some() && !root.focus_child && event.key == 106 {
                root.focus_child = true;
                root.reveal_child(true, hidden);
                return true;
            }

            // A submenu opened by hover has no keyboard focus. Any key that does not open it
            // dismisses it, and Left or Escape stop there.
            if root.child.is_some() && !root.focus_child && !opens_submenu(event.key) {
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

#[cfg(test)]
mod tests {
    use super::opens_submenu;
    use stilra_app::ui::widgets::{Menu, MenuAction};

    /// The submenu a key would open must not be dismissed by that key first.
    #[test]
    fn every_key_that_activates_a_row_keeps_its_submenu() {
        for key in 0..=0xff {
            let activates =
                Menu::actions(1, |_| true).key_action(key, 1, |_| true) == MenuAction::Activate(0);

            assert!(!activates || opens_submenu(key), "key {key}");
        }
    }
}
