//! The context menu of an app tile: rows, their actions and the keyboard handling.

use crate::{
    Screen, State, desktop::WindowHandle, popup::Detail, rail_actions::RailAction, widgets::Kind,
};

use stilra_desktop::AppGroup;
use stilra_ui::widgets::{Menu, MenuAction as MenuInput};
use wayland_client::protocol::wl_seat::WlSeat;

/// Window titles listed at most.
const MAX_TITLES: usize = 8;
const ROW_HEIGHT: i32 = 28;
const PADDING: i32 = 6;
const WIDTH: i32 = 240;

#[derive(Clone)]
pub enum MenuAction {
    /// Start another instance of the app with this desktop file ID.
    NewWindow(String),
    Window(WindowHandle),
    Minimize(WindowHandle),
    /// Write this bookmark list to the config file.
    SetBookmarks(Vec<String>),
    /// Close the focused window of the app with these window app IDs.
    CloseWindow(Vec<String>),
    /// Close every window of the app with these window app IDs.
    QuitAll(Vec<String>),
    Tray(crate::tray::MenuAction),
}

pub struct MenuRow {
    pub label: String,
    pub action: MenuAction,
    pub enabled: bool,
    pub icon: Option<crate::tray::MenuIcon>,
    pub separator: bool,
}

pub struct AppMenu {
    /// Rail widget index of the tile the menu belongs to.
    pub widget: usize,
    /// App key of that tile; a different key at the index closes the menu.
    pub key: String,
    pub rows: Vec<MenuRow>,
    pub view: Menu,
    /// Seat and serial of the click that opened the menu; the popup grabs with them.
    pub grab: Option<(WlSeat, u32)>,
    pub tray: Option<(stilra_tray::ItemId, Vec<i32>)>,
    pub tray_revision: u64,
}

impl AppMenu {
    /// Rows for `app`: `bookmarks` is the current bookmark list, `windows` the app's windows.
    pub fn new(
        widget: usize,
        app: &AppGroup,
        bookmarks: &[String],
        windows: &[crate::desktop::WindowInfo],
    ) -> Self {
        let running = !windows.is_empty();
        let mut rows = vec![MenuRow {
            label: "New window".into(),
            action: MenuAction::NewWindow(app.key.clone()),
            enabled: app.installed,
            icon: None,
            separator: false,
        }];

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
                separator: false,
            });
        }

        let mut next = bookmarks.to_vec();

        if app.bookmarked {
            next.retain(|key| *key != app.key);
        } else {
            next.push(app.key.clone());
        }

        rows.push(MenuRow {
            label: if app.bookmarked {
                "Unpin"
            } else {
                "Pin to rail"
            }
            .into(),
            action: MenuAction::SetBookmarks(next),
            enabled: app.installed,
            icon: None,
            separator: false,
        });
        rows.push(MenuRow {
            label: "Close window".into(),
            action: MenuAction::CloseWindow(app.ids.clone()),
            enabled: windows.iter().any(|window| window.active),
            icon: None,
            separator: false,
        });
        rows.push(MenuRow {
            label: "Quit all".into(),
            action: MenuAction::QuitAll(app.ids.clone()),
            enabled: running,
            icon: None,
            separator: false,
        });

        let view = Menu::actions(rows.len(), |index| rows[index].enabled)
            .row_height(ROW_HEIGHT)
            .padding(PADDING);

        Self {
            widget,
            key: app.key.clone(),
            rows,
            view,
            grab: None,
            tray: None,
            tray_revision: 0,
        }
    }

    /// Popup size.
    pub fn size(&self) -> (i32, i32) {
        if self.tray.is_some() && self.tray_revision == 0 {
            return (0, 0);
        }

        (WIDTH, self.view.actions_height(self.rows.len().max(1)))
    }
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

        let bookmarks: Vec<String> = rail
            .plan
            .apps
            .iter()
            .filter(|app| app.bookmarked)
            .map(|app| app.key.clone())
            .collect();
        let windows = self.desktop.app_windows(&app.ids);
        let mut menu = AppMenu::new(index, app, &bookmarks, &windows);

        menu.grab = self.seat.wl_seat().cloned().map(|seat| (seat, serial));
        screen.app_menu = Some(menu);
        screen.detail = Some(Detail::AppMenu(index));
        screen.tip_hover = None;
    }
}

impl Screen {
    /// Closes the menu when its tile is gone or replaced; call after the rail changes.
    pub fn check_app_menu(&mut self) {
        let Some(menu) = &self.app_menu else { return };

        let same = if let Some((id, _)) = menu.tray {
            self.rail
                .as_ref()
                .and_then(|rail| rail.widgets.get(menu.widget))
                .is_some_and(|widget| widget.kind == Kind::Tray(id))
        } else {
            self.rail
                .as_ref()
                .and_then(|rail| rail.app_at(menu.widget))
                .is_some_and(|app| app.key == menu.key)
        };

        if !same {
            self.close_app_menu();
        }
    }

    pub fn close_app_menu(&mut self) {
        if matches!(self.detail, Some(Detail::AppMenu(_))) {
            self.detail = None;
        }

        self.app_menu = None;
    }

    /// Runs the menu row `row` when enabled, then closes the menu.
    pub fn run_menu_row(&mut self, row: usize) {
        let Some(menu) = &self.app_menu else { return };
        let Some(item) = menu.rows.get(row).filter(|item| item.enabled) else {
            return;
        };

        if let MenuAction::Tray(action) = item.action {
            self.tray_commands.push(crate::tray::Command::Menu(action));

            if matches!(action, crate::tray::MenuAction::Click(..)) {
                self.close_app_menu();
            }

            return;
        }

        self.rail_actions
            .push(RailAction::Menu(item.action.clone()));
        self.close_app_menu();
    }

    /// Pointer over the menu popup at popup coordinates `position`.
    pub fn hover_app_menu(&mut self, position: Option<(f64, f64)>) {
        let Some(popup) = &mut self.popup else { return };
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        let position = position.map(|(x, y)| (x as i32, y as i32));

        if menu
            .view
            .hover_action(popup.bounds(), menu.rows.len(), position, |index| {
                menu.rows[index].enabled
            })
        {
            popup.dirty = true;
        }
    }

    /// A key press while the menu is open.
    pub fn app_menu_key(&mut self, key: u32) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        match menu
            .view
            .key_action(key, menu.rows.len(), |index| menu.rows[index].enabled)
        {
            MenuInput::Activate(row) => self.run_menu_row(row),
            MenuInput::Close => self.close_app_menu(),
            MenuInput::Redraw => {
                if let Some(popup) = &mut self.popup {
                    popup.dirty = true;
                }
            }
            MenuInput::Keep | MenuInput::Toggle(..) | MenuInput::Slide(..) => {}
        }
    }

    /// Queues the menu of the keyboard-focused app tile; `false` when focus is elsewhere.
    pub fn menu_for_focus(&mut self, serial: u32) -> bool {
        let Some(index) = self.rail.as_ref().and_then(|rail| rail.focus.current()) else {
            return false;
        };

        if !self.is_app_tile(index) {
            return false;
        }

        self.rail_actions
            .push(RailAction::OpenMenu { index, serial });

        true
    }

    /// Whether widget `index` is an app tile that can open a menu.
    pub fn is_app_tile(&self, index: usize) -> bool {
        self.rail
            .as_ref()
            .is_some_and(|rail| matches!(rail.widgets[index].kind, Kind::Dock(_)))
    }
}
