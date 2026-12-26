//! The context menu of an app tile: rows, their actions and the keyboard handling.

use crate::{
    Screen, State, dashboard::popup::Detail, rail::rail_actions::RailAction, rail::widgets::Kind,
    session::desktop::WindowHandle,
};

mod input;
mod submenu;

use std::path::{Path, PathBuf};
use stilra_desktop::AppGroup;
use stilra_ui::{
    IconKind, Scale, Text,
    widgets::{Menu, MenuAction as MenuInput, MenuRows, MenuStack, PopupIcon, PopupItem},
};

use wayland_client::protocol::wl_seat::WlSeat;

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
    Tray(crate::rail::tray::MenuAction),
    TrayEdit(crate::rail::tray::preferences::Edit),
    TrayPage(usize),
}

pub struct MenuRow {
    pub label: String,
    pub action: MenuAction,
    pub enabled: bool,
    pub icon: Option<crate::rail::tray::MenuIcon>,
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
            MenuAction::Tray(crate::rail::tray::MenuAction::Page(_, Some(_)))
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
    windows: Vec<crate::session::desktop::WindowInfo>,
    writable: bool,
    /// App key of that tile; a different key at the index closes the menu.
    pub key: Option<String>,
    pub(crate) restore_focus: bool,
    /// Rows of the top page.
    pub rows: Vec<MenuRow>,
    /// Rows of the pages before it.
    pub(crate) parent_rows: Vec<Vec<MenuRow>>,
    pub stack: MenuStack,
    scroll: stilra_app::ScrollFeed,
    /// Seat and serial of the click that opened the menu; the popup grabs with them.
    pub grab: Option<(WlSeat, u32)>,
    pub tray: Option<(stilra_tray::ItemId, Vec<i32>)>,
    pub tray_revision: u64,
}

/// The rows of every page of an [`AppMenu`], for the stack.
pub(crate) struct Pages<'a> {
    parents: &'a [Vec<MenuRow>],
    top: &'a [MenuRow],
}

impl Pages<'_> {
    fn page(&self, page: usize) -> &[MenuRow] {
        self.parents.get(page).map_or(self.top, Vec::as_slice)
    }
}

impl MenuRows for Pages<'_> {
    fn count(&self, page: usize) -> usize {
        self.page(page).len()
    }

    fn item(&self, page: usize, row: usize) -> PopupItem<'_> {
        self.page(page)[row].popup()
    }
}

impl AppMenu {
    /// Rows for an app tile, its current windows and any known portable launch.
    pub fn new(
        widget: usize,
        app: &AppGroup,
        windows: &[crate::session::desktop::WindowInfo],
        image: Option<(&Path, &str)>,
        writable: bool,
    ) -> Self {
        let running = !windows.is_empty();
        let mut rows = launcher_rows(app);

        for window in windows {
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
            enabled: writable && (app.bookmarked || app.installed || image.is_some()),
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
        menu.windows = windows.to_vec();
        menu.writable = writable;

        menu
    }

    pub(crate) fn with_rows(widget: usize, rows: Vec<MenuRow>) -> Self {
        let view = Menu::actions(rows.len(), |index| rows[index].enabled).frosted();

        Self {
            widget,
            key: None,
            windows: Vec::new(),
            writable: false,
            restore_focus: false,
            rows,
            parent_rows: Vec::new(),
            stack: MenuStack::new(view),
            scroll: Default::default(),
            grab: None,
            tray: None,
            tray_revision: 0,
        }
    }

    pub(crate) fn is_tray_settings(&self) -> bool {
        self.tray.is_none() && self.key.is_none()
    }

    /// Popup size.
    pub fn size(&mut self, text: &mut Text, scale: Scale, height: i32) -> (i32, i32) {
        if self.tray.is_some() && self.tray_revision == 0 {
            return (0, 0);
        }

        let (stack, rows) = self.split();

        stack.size_in(text, scale, &rows, stilra_wlclient::monotonic_ns(), height)
    }

    /// The stack with the rows of its pages.
    pub fn split(&mut self) -> (&mut MenuStack, Pages<'_>) {
        (
            &mut self.stack,
            Pages {
                parents: &self.parent_rows,
                top: &self.rows,
            },
        )
    }

    pub fn hit(&self) -> Option<usize> {
        self.stack.hit()
    }

    pub fn shows_icon(&self, id: &str) -> bool {
        self.rows
            .iter()
            .chain(self.parent_rows.iter().flatten())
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
    pub fn open_app_menu(&mut self, output: u32, index: usize, serial: u32, writable: bool) {
        let Some(screen) = self.screens.get_mut(output) else {
            return;
        };

        let Some(rail) = &screen.rail else { return };
        let Some(app) = rail.app_at(index) else {
            return;
        };

        let windows = self.desktop.app_windows(&app.ids);
        let image = self.desktop.launches.running_image(&app.ids);
        let mut menu = AppMenu::new(index, app, &windows, image, writable);

        menu.grab = self.seat.wl_seat().cloned().map(|seat| (seat, serial));
        screen.app_menu = Some(menu);
        screen.detail = Some(Detail::AppMenu(index));
        screen.tip.hover = None;
    }
}
