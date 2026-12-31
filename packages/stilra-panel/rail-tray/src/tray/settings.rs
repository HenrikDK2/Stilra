//! Visibility controls for registered, overflowed and hidden offline tray items.

use super::{AppMenu, Item, MenuRow, Tray, menu_view, preferences, tooltip};
use crate::app_menu::MenuAction;
use panel_session::Config;
use stilra_ui::IconKind;

const PAGE_SIZE: usize = 7;

/// Builds a tray visibility settings menu anchored at `index`.
pub fn build_menu(
    index: usize,
    tray: Option<&Tray>,
    config: &Config,
    grab: Option<(wayland_client::protocol::wl_seat::WlSeat, u32)>,
    keyboard: bool,
) -> AppMenu {
    let mut menu = AppMenu::with_rows(index, rows(tray, config, 0));
    if !keyboard {
        menu.grab = grab;
    }
    menu.restore_focus = keyboard;
    menu
}

/// Switches an open tray settings menu to `page`, returning `true` when updated.
pub fn set_page(menu: &mut AppMenu, tray: Option<&Tray>, config: &Config, page: usize) -> bool {
    if !menu.is_tray_settings() {
        return false;
    }

    menu.rows = rows(tray, config, page);
    menu.stack.replace(menu_view(&menu.rows));
    true
}

/// Whether the tray menu has anything to list: a shown item or a hidden preference.
pub fn has_entries(tray: Option<&Tray>, config: &Config) -> bool {
    !config.tray_hidden.is_empty()
        || preferences::visible_items(tray, config)
            .any(|item| preferences::preference_id(item).is_some())
}

fn rows(tray: Option<&Tray>, config: &Config, page: usize) -> Vec<MenuRow> {
    // Membership only; `entries` keeps the order.
    let mut ids = std::collections::HashSet::new();
    let mut entries = Vec::new();

    for item in preferences::visible_items(tray, config) {
        if let Some(id) = preferences::preference_id(item)
            && ids.insert(id)
        {
            entries.push((id, Some(item), false));
        }
    }

    for id in &config.tray_hidden {
        if ids.insert(id.as_str()) {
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
