//! The context menu of an app tile: rows, their actions and the keyboard handling.

use crate::{
    Screen, State, desktop::WindowHandle, popup::Detail, rail_actions::RailAction, widgets::Kind,
};

#[path = "app_menu/input.rs"]
mod input;
#[path = "app_menu/submenu.rs"]
mod submenu;

use std::path::{Path, PathBuf};
use stilra_desktop::AppGroup;
use stilra_ui::{
    IconKind, Rect, Scale, Text,
    widgets::{Menu, MenuAction as MenuInput, PopupIcon, PopupItem},
};

use wayland_client::protocol::wl_seat::WlSeat;

/// Window titles listed at most.
const MAX_TITLES: usize = 8;

#[derive(Clone)]
pub enum MenuAction {
    Launch(String),
    /// Start another instance of the app with this desktop file ID.
    NewWindow(String),
    Window(WindowHandle),
    Minimize(WindowHandle),
    Pin(String),
    PinImage(PathBuf, String),
    Unpin(String),
    /// Close the focused window of the app with these window app IDs.
    CloseWindow(Vec<String>),
    /// Close every window of the app with these window app IDs.
    QuitAll(Vec<String>),
    Tray(crate::tray::MenuAction),
    TrayEdit(crate::tray::preferences::Edit),
    TrayPage(usize),
}

pub struct MenuRow {
    pub label: String,
    pub action: MenuAction,
    pub enabled: bool,
    pub icon: Option<crate::tray::MenuIcon>,
    pub symbol: Option<IconKind>,
    pub separator: bool,
}

impl MenuRow {
    fn shows_icon(&self, id: &str) -> bool {
        matches!(&self.action, MenuAction::Launch(app) if app == id)
            || self.icon.as_ref().is_some_and(|icon| icon.name == id)
    }

    pub fn popup(&self) -> PopupItem<'_> {
        if self.separator {
            return PopupItem::separator();
        }

        let mut item = PopupItem::new(&self.label).enabled(self.enabled);

        if matches!(
            self.action,
            MenuAction::Tray(crate::tray::MenuAction::Page(_, Some(_)))
        ) {
            item = item.submenu();
        }

        item.section = matches!(
            self.action,
            MenuAction::Pin(_)
                | MenuAction::PinImage(..)
                | MenuAction::Unpin(_)
                | MenuAction::CloseWindow(_)
        );
        item.destructive = matches!(
            self.action,
            MenuAction::CloseWindow(_) | MenuAction::QuitAll(_)
        );
        item.icon = if let Some(icon) = &self.icon {
            if icon.name.is_empty() {
                icon.pixels.as_ref().map(PopupIcon::Image)
            } else {
                Some(PopupIcon::Application(&icon.name))
            }
        } else {
            self.symbol.map(PopupIcon::Symbol)
        };

        if let MenuAction::Launch(id) = &self.action {
            item = item.application(id);
        }

        item
    }
}

pub struct AppMenu {
    /// Rail widget index of the tile the menu belongs to.
    pub widget: usize,
    /// App key of that tile; a different key at the index closes the menu.
    pub key: Option<String>,
    pub(crate) restore_focus: bool,
    pub rows: Vec<MenuRow>,
    pub view: Menu,
    pub(crate) feedback: stilra_ui::interact::PointerFeedback<usize>,
    /// Seat and serial of the click that opened the menu; the popup grabs with them.
    pub grab: Option<(WlSeat, u32)>,
    pub tray: Option<(stilra_tray::ItemId, Vec<i32>)>,
    pub tray_revision: u64,
    pub(crate) measured: Option<(i32, i32)>,
    pub(crate) parent_pages: Vec<MenuPage>,
    pub(crate) opening: Option<usize>,
    pub(crate) bounds: Rect,
    pub(crate) hovered_page: Option<usize>,
}

pub(crate) struct MenuPage {
    pub rows: Vec<MenuRow>,
    pub view: Menu,
    pub(crate) feedback: stilra_ui::interact::PointerFeedback<usize>,
    pub bounds: Rect,
    pub anchor: usize,
}

impl AppMenu {
    /// Rows for an app tile, its current windows and any known portable launch.
    pub fn new(
        widget: usize,
        app: &AppGroup,
        windows: &[crate::desktop::WindowInfo],
        image: Option<(&Path, &str)>,
    ) -> Self {
        let running = !windows.is_empty();
        let mut rows = launcher_rows(app);

        for window in windows.iter().take(MAX_TITLES) {
            if let Some(handle) = &window.handle {
                let title = if window.title.is_empty() {
                    &app.name
                } else {
                    &window.title
                };

                rows.push(MenuRow {
                    label: if window.minimized {
                        format!("{title} (minimized)")
                    } else {
                        title.clone()
                    },
                    action: MenuAction::Window(handle.clone()),
                    enabled: true,
                    icon: None,
                    symbol: Some(IconKind::Window),
                    separator: false,
                });
            }
        }

        if let Some(window) = windows
            .iter()
            .find(|window| window.active)
            .or_else(|| windows.iter().find(|window| !window.minimized))
            && let Some(handle) = &window.handle
        {
            rows.push(MenuRow {
                label: "Minimize window".into(),
                action: MenuAction::Minimize(handle.clone()),
                enabled: true,
                icon: None,
                symbol: Some(IconKind::WindowMinimize),
                separator: false,
            });
        }

        rows.push(MenuRow {
            label: if app.bookmarked {
                "Unpin"
            } else {
                "Pin to rail"
            }
            .into(),
            action: if app.bookmarked {
                MenuAction::Unpin(app.key.clone())
            } else if let Some((path, id)) = image.filter(|_| !app.installed) {
                MenuAction::PinImage(path.to_owned(), id.to_owned())
            } else {
                MenuAction::Pin(app.key.clone())
            },
            enabled: app.bookmarked || app.installed || image.is_some(),
            icon: None,
            symbol: Some(IconKind::Pin),
            separator: false,
        });
        rows.push(MenuRow {
            label: "Close window".into(),
            action: MenuAction::CloseWindow(app.ids.clone()),
            enabled: windows.iter().any(|window| window.active),
            icon: None,
            symbol: Some(IconKind::Close),
            separator: false,
        });
        rows.push(MenuRow {
            label: "Quit all".into(),
            action: MenuAction::QuitAll(app.ids.clone()),
            enabled: running,
            icon: None,
            symbol: Some(IconKind::Power),
            separator: false,
        });

        let mut menu = Self::with_rows(widget, rows);
        menu.key = Some(app.key.clone());

        menu
    }

    pub(crate) fn with_rows(widget: usize, rows: Vec<MenuRow>) -> Self {
        let view = Menu::actions(rows.len(), |index| rows[index].enabled);

        Self {
            widget,
            key: None,
            restore_focus: false,
            rows,
            view,
            grab: None,
            tray: None,
            tray_revision: 0,
            measured: None,
            parent_pages: Vec::new(),
            opening: None,
            bounds: Rect::default(),
            hovered_page: None,
            feedback: Default::default(),
        }
    }

    pub(crate) fn is_tray_settings(&self) -> bool {
        self.tray.is_none() && self.key.is_none()
    }

    /// Popup size.
    pub fn size(&mut self, text: &mut Text, scale: Scale) -> (i32, i32) {
        if self.tray.is_some() && self.tray_revision == 0 {
            return (0, 0);
        }

        if let Some(size) = self.measured {
            return size;
        }

        let mut x = 0;
        let mut y = 0;
        let mut bottom = 0;

        for page in &mut self.parent_pages {
            let (width, height) = Menu::popup_size(text, scale, page.rows.len(), |index| {
                page.rows[index].popup()
            });
            page.bounds = Rect::new(x, y, width, height);
            bottom = bottom.max(page.bounds.bottom());
            x = page.bounds.right();
            y = page
                .view
                .popup_row(page.bounds, page.anchor, |index| page.rows[index].popup())
                .y
                - Menu::POPUP_ROW_INSET;
        }

        let (width, height) = Menu::popup_size(text, scale, self.rows.len(), |index| {
            self.rows[index].popup()
        });
        self.bounds = Rect::new(x, y, width, height);
        let size = (self.bounds.right(), bottom.max(self.bounds.bottom()));
        self.measured = Some(size);

        size
    }

    pub fn hit(&self) -> Option<usize> {
        self.hovered_page.map_or_else(
            || self.view.hovered_action(),
            |page| self.parent_pages[page].view.hovered_action(),
        )
    }

    pub fn shows_icon(&self, id: &str) -> bool {
        self.rows
            .iter()
            .chain(self.parent_pages.iter().flat_map(|page| &page.rows))
            .any(|row| row.shows_icon(id))
    }
}

fn launcher_rows(app: &AppGroup) -> Vec<MenuRow> {
    vec![
        MenuRow {
            label: app.name.clone(),
            action: MenuAction::Launch(app.key.clone()),
            enabled: app.installed,
            icon: None,
            symbol: None,
            separator: false,
        },
        MenuRow {
            label: "New window".into(),
            action: MenuAction::NewWindow(app.key.clone()),
            enabled: app.installed,
            icon: None,
            symbol: Some(IconKind::NewWindow),
            separator: false,
        },
    ]
}

impl State {
    /// Opens the menu of app tile `index` on `output`, replacing any rail popup.
    pub fn open_app_menu(&mut self, output: u32, index: usize, serial: u32) {
        let Some(screen) = self.screens.get_mut(output) else {
            return;
        };

        let Some(rail) = &screen.rail else { return };
        let Some(app) = rail.app_at(index) else {
            return;
        };

        let windows = self.desktop.app_windows(&app.ids);
        let image = self.desktop.launches.running_image(&app.ids);
        let mut menu = AppMenu::new(index, app, &windows, image);

        menu.grab = self.seat.wl_seat().cloned().map(|seat| (seat, serial));
        screen.app_menu = Some(menu);
        screen.detail = Some(Detail::AppMenu(index));
        screen.tip_hover = None;
    }
}
