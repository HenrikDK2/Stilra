//! Visibility controls for registered, overflowed and hidden offline tray items.

use super::{AppMenu, Detail, Item, MenuRow, Screen, State, Tray, menu_view, preferences, tooltip};
use crate::{Content, app_menu::MenuAction};
use stilra_ui::IconKind;

const PAGE_SIZE: usize = 7;

impl State {
    pub(crate) fn open_tray_settings(
        &mut self,
        output: u32,
        index: usize,
        serial: u32,
        keyboard: bool,
        content: &Content,
    ) {
        if !has_entries(content) {
            return;
        }

        let Some(screen) = self
            .screens
            .get_mut(output)
            .filter(|screen| screen.is_clock(index))
        else {
            return;
        };

        let mut menu = AppMenu::with_rows(index, rows(content, 0));

        if !keyboard {
            menu.grab = self.seat.wl_seat().cloned().map(|seat| (seat, serial));
        }

        menu.restore_focus = keyboard;
        screen.set_drawer(None);
        screen.tip_hovered(None);
        screen.app_menu = Some(menu);
        screen.detail = Some(Detail::AppMenu(index));
    }
}

impl Screen {
    pub(crate) fn tray_settings_page(&mut self, content: &Content, page: usize) {
        let Some(menu) = self
            .app_menu
            .as_mut()
            .filter(|menu| menu.is_tray_settings())
        else {
            return;
        };

        menu.rows = rows(content, page);
        menu.view = menu_view(&menu.rows);
        menu.measured = None;
        menu.feedback = Default::default();

        if let Some(popup) = &mut self.popup {
            popup.dirty = true;
        }
    }
}

/// Whether the tray menu has anything to list: a shown item or a hidden preference.
pub(crate) fn has_entries(content: &Content) -> bool {
    !content.config.tray_hidden.is_empty()
        || preferences::visible_items(content.services.tray.as_ref(), &content.config)
            .any(|item| preferences::preference_id(item).is_some())
}

fn rows(content: &Content, page: usize) -> Vec<MenuRow> {
    let tray = content.services.tray.as_ref();
    let mut ids = Vec::new();
    let mut entries = Vec::new();

    for item in preferences::visible_items(tray, &content.config) {
        if let Some(id) = preferences::preference_id(item)
            && !ids.contains(&id)
        {
            ids.push(id);
            entries.push((id, Some(item), false));
        }
    }

    for id in &content.config.tray_hidden {
        if !ids.contains(&id.as_str()) {
            ids.push(id);

            let item = tray
                .into_iter()
                .flat_map(Tray::items)
                .find(|item| preferences::preference_id(item) == Some(id.as_str()));
            entries.push((id, item, true));
        }
    }

    let page = page.min(entries.len().saturating_sub(1) / PAGE_SIZE);
    let skip = page * PAGE_SIZE;
    let more = skip + PAGE_SIZE < entries.len();
    let mut rows = Vec::new();

    if page > 0 {
        rows.push(page_row("Previous items", page - 1, IconKind::ChevronLeft));
    }

    rows.extend(
        entries
            .into_iter()
            .skip(skip)
            .take(PAGE_SIZE)
            .map(|(id, item, hidden)| visibility_row(id, item, hidden)),
    );

    if more {
        rows.push(page_row("More items", page + 1, IconKind::ChevronRight));
    }

    if rows.is_empty() {
        rows.push(MenuRow {
            label: "No tray items".into(),
            action: MenuAction::TrayPage(0),
            enabled: false,
            icon: None,
            symbol: None,
            separator: false,
        });
    }

    rows
}

fn visibility_row(id: &str, item: Option<&Item>, hidden: bool) -> MenuRow {
    let name = item.map_or(id, |item| {
        let title = tooltip(item).0;

        if title.is_empty() { id } else { title }
    });

    let (label, edit) = if hidden {
        let suffix = if item.is_none() { " (offline)" } else { "" };

        (
            format!("Show {name}{suffix}"),
            preferences::Edit::Show(id.into()),
        )
    } else {
        (format!("Hide {name}"), preferences::Edit::Hide(id.into()))
    };

    MenuRow {
        label,
        action: MenuAction::TrayEdit(edit),
        enabled: true,
        icon: None,
        symbol: None,
        separator: false,
    }
}

fn page_row(label: &str, page: usize, symbol: IconKind) -> MenuRow {
    MenuRow {
        label: label.into(),
        action: MenuAction::TrayPage(page),
        enabled: true,
        icon: None,
        symbol: Some(symbol),
        separator: false,
    }
}
