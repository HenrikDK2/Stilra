use super::{Detail, MenuAction, MenuIcon, MenuRow, Screen, State, Tray, menu_row, menu_view};
use stilra_tray::Toggle;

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
            menu.rows.clear();

            if !parents.is_empty() {
                menu.rows
                    .push(menu_row("‹ Back".into(), MenuAction::Page(*id, None)));
            }

            for row in rows {
                let action = if row.submenu {
                    MenuAction::Page(*id, Some(row.id))
                } else {
                    MenuAction::Click(*id, row.id)
                };

                let marker = match row.toggle {
                    Some(Toggle::Check(1)) => "☑ ",
                    Some(Toggle::Check(_)) => "☐ ",
                    Some(Toggle::Radio(1)) => "◉ ",
                    Some(Toggle::Radio(_)) => "○ ",
                    None => "",
                };

                let label = row
                    .label
                    .replace("__", "\0")
                    .replace('_', "")
                    .replace('\0', "_");
                let arrow = if row.submenu { "  ›" } else { "" };
                menu.rows.push(MenuRow {
                    enabled: row.enabled && !row.separator,
                    separator: row.separator,
                    label: format!("{marker}{label}{arrow}"),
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
