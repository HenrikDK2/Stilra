use super::{Detail, MenuAction, MenuIcon, MenuRow, Screen, State, Tray, menu_row, menu_view};
use stilra_tray::Toggle;
use stilra_ui::IconKind;

// Include the root. Each service page caps text, decoded pixels and raster caches.
const MAX_PAGES: usize = 8;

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

            install_page(menu, *id, parents.len(), rows);

            if let Some(popup) = &mut self.popup {
                popup.dirty = true;
            }
        }
    }
}

fn install_page(
    menu: &mut super::AppMenu,
    id: super::ItemId,
    depth: usize,
    rows: &[stilra_tray::Row],
) {
    if let Some(anchor) = menu.stack.opening.take() {
        menu.stack.open(anchor, Default::default());
        menu.parent_rows.push(std::mem::take(&mut menu.rows));
    }

    menu.stack.truncate_parents(depth);
    menu.parent_rows.truncate(depth);
    menu.rows.clear();

    if depth > 0 {
        menu.rows
            .push(menu_row("Back".into(), MenuAction::Page(id, None)));
    }

    for row in rows {
        let action = if row.submenu {
            MenuAction::Page(id, Some(row.id))
        } else {
            MenuAction::Click(id, row.id)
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
            enabled: row.enabled && !row.separator && (!row.submenu || depth + 1 < MAX_PAGES),
            separator: row.separator,
            label,
            symbol,
            icon: (!row.icon_name.is_empty() || row.icon_data.is_some()).then(|| MenuIcon {
                name: row.icon_name.clone(),
                pixels: row.icon_data.clone(),
            }),
            action: crate::rail::app_menu::MenuAction::Tray(action),
        });
    }

    menu.stack.replace(menu_view(&menu.rows));
}

pub(super) fn navigate(parents: &mut Vec<i32>, depth: usize, next: Option<i32>) -> Option<i32> {
    // A pending submenu is not an ancestor. Another request from the visible
    // page supersedes it before its D-Bus layout can join the stack.
    parents.truncate(depth);

    if let Some(page) = next {
        if parents.len() + 1 >= MAX_PAGES {
            return None;
        }
        parents.push(page);
    } else {
        parents.pop();
    }
    Some(parents.last().copied().unwrap_or(0))
}

#[test]
fn back_works_with_a_full_tray_stack() {
    let mut parents = Vec::new();
    let mut menu = super::AppMenu::with_rows(0, Vec::new());
    let row = stilra_tray::Row {
        id: 1,
        label: "x".repeat(512),
        separator: false,
        enabled: true,
        submenu: true,
        toggle: None,
        icon_name: String::new(),
        icon_data: None,
    };
    for depth in 0..8 {
        let mut rows = vec![];
        for id in 1..=4 {
            rows.push(stilra_tray::Row {
                id,
                icon_data: stilra_icons::PixelIcon::argb(256, 256, vec![0xff00ff00; 256 * 256]),
                label: row.label.clone(),
                icon_name: String::new(),
                toggle: None,
                ..row
            });
        }
        install_page(&mut menu, 9, depth, &rows);
        if depth < 7 {
            let page = (depth + 1) as i32;
            assert_eq!(
                navigate(&mut parents, menu.stack.parents(), Some(page)),
                Some(page)
            );
            menu.stack.opening = Some(usize::from(depth > 0));
        }
    }
    assert_eq!(menu.stack.parents(), 7);
    assert_eq!(menu.parent_rows.len(), 7);
    assert!(menu.rows[0].enabled && menu.rows[0].label == "Back");
    assert!(!menu.rows[1].enabled);
    assert_eq!(navigate(&mut parents, menu.stack.parents(), Some(8)), None);
    assert_eq!(parents.len(), 7);
    let mut artwork = 0;
    let mut text = 0;
    for item in menu.parent_rows.iter().flatten().chain(&menu.rows) {
        text += item.label.len();
        if let Some(icon) = item.icon.as_ref().and_then(|icon| icon.pixels.as_ref()) {
            let (width, height) = icon.size();
            artwork += width * height * 4;
        }
    }
    assert_eq!(artwork, 8 << 20);
    assert_eq!(text, 8 * 4 * 512 + 7 * 4);
    for page in (0..7).rev() {
        assert_eq!(
            navigate(&mut parents, menu.stack.parents(), None),
            Some(page)
        );
        install_page(&mut menu, 9, parents.len(), std::slice::from_ref(&row));
        assert_eq!(menu.stack.parents(), parents.len());
        assert_eq!(menu.parent_rows.len(), parents.len());
        assert!(menu.rows.last().unwrap().enabled);
    }
    assert!(parents.is_empty());
}
