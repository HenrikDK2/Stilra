use super::{Detail, MenuAction, MenuIcon, MenuRow, Screen, State, Tray, menu_row, menu_view};
use stilra_tray::Toggle;
use stilra_ui::IconKind;

impl State {
    pub(crate) fn prune_tray_menu(&self, tray: Option<&mut Tray>) {
        if let Some(tray) = tray
            && let Some(id) = tray.menu_item()
            && !self.screens.iter().any(|(_, screen)| {
                matches!(screen.detail, Some(Detail::AppMenu(_)))
                    && screen
                        .app_menu
                        .as_ref()
                        .and_then(|menu| menu.tray.as_ref())
                        .is_some_and(|(item, _)| *item == id)
            })
        {
            tray.close_menu();
        }
    }
}

impl Screen {
    pub(super) fn refresh_tray_menu(&mut self, tray: Option<&Tray>) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        let Some((id, parents)) = &menu.tray else {
            return;
        };

        if tray.and_then(Tray::menu_item) != Some(*id) {
            self.close_app_menu();
            return;
        }

        if let Some((revision, rows)) = tray.and_then(|tray| tray.menu_rows(*id))
            && revision != menu.tray_revision
        {
            menu.tray_revision = revision;
            menu.measured = None;

            if let Some(anchor) = menu.opening.take() {
                menu.parent_pages.push(crate::app_menu::MenuPage {
                    rows: std::mem::take(&mut menu.rows),
                    view: std::mem::take(&mut menu.view),
                    feedback: std::mem::take(&mut menu.feedback),
                    bounds: menu.bounds,
                    anchor,
                });
            }

            menu.parent_pages.truncate(parents.len());
            menu.hovered_page = None;
            menu.feedback = Default::default();
            menu.rows.clear();

            if !parents.is_empty() {
                menu.rows
                    .push(menu_row("Back".into(), MenuAction::Page(*id, None)));
            }

            for row in rows {
                let action = if row.submenu {
                    MenuAction::Page(*id, Some(row.id))
                } else {
                    MenuAction::Click(*id, row.id)
                };

                let symbol = match row.toggle {
                    Some(Toggle::Check(1) | Toggle::Radio(1)) => Some(IconKind::Check),
                    Some(Toggle::Check(_) | Toggle::Radio(_)) => Some(IconKind::Window),
                    None => None,
                };

                let label = row
                    .label
                    .replace("__", "\0")
                    .replace('_', "")
                    .replace('\0', "_");
                menu.rows.push(MenuRow {
                    enabled: row.enabled && !row.separator,
                    separator: row.separator,
                    label,
                    symbol,
                    icon: (!row.icon_name.is_empty() || row.icon_data.is_some()).then(|| {
                        MenuIcon {
                            name: row.icon_name.clone(),
                            pixels: row.icon_data.clone(),
                        }
                    }),
                    action: crate::app_menu::MenuAction::Tray(action),
                });
            }

            menu.view = menu_view(&menu.rows);

            if let Some(popup) = &mut self.popup {
                popup.dirty = true;
            }
        }
    }
}
