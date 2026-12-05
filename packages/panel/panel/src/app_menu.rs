//! The context menu of an app tile: rows, their actions and the keyboard handling.

use crate::{
    Screen, State, desktop::WindowHandle, dock::AppSlot, popup::Detail, rail_actions::RailAction,
    widgets::Kind,
};

use stilra_ui::Rect;
use wayland_client::protocol::wl_seat::WlSeat;

/// Window titles listed at most.
const MAX_TITLES: usize = 8;
const ROW_HEIGHT: i32 = 28;
const PADDING: i32 = 6;
const WIDTH: i32 = 240;
/// Space the notch takes left of the body.
const NOTCH: i32 = 12;

const KEY_ESCAPE: u32 = 1;
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_UP: u32 = 103;
const KEY_DOWN: u32 = 108;

#[derive(Clone)]
pub enum MenuAction {
    /// Start another instance of the app with this desktop file ID.
    NewWindow(String),
    Window(WindowHandle),
    /// Write this bookmark list to the config file.
    SetBookmarks(Vec<String>),
    /// Close the focused window of the app with these window app IDs.
    CloseWindow(Vec<String>),
    /// Close every window of the app with these window app IDs.
    QuitAll(Vec<String>),
}

pub struct MenuRow {
    pub label: String,
    pub action: MenuAction,
    pub enabled: bool,
}

pub struct AppMenu {
    /// Rail widget index of the tile the menu belongs to.
    pub widget: usize,
    /// App key of that tile; a different key at the index closes the menu.
    pub key: String,
    pub rows: Vec<MenuRow>,
    pub selected: usize,
    pub hover: Option<usize>,
    /// Seat and serial of the click that opened the menu; the popup grabs with them.
    pub grab: Option<(WlSeat, u32)>,
}

impl AppMenu {
    /// Rows for `app`: `bookmarks` is the current bookmark list, `windows` the app's windows.
    pub fn new(
        widget: usize,
        app: &AppSlot,
        bookmarks: &[String],
        windows: &[crate::desktop::WindowInfo],
    ) -> Self {
        let running = !windows.is_empty();
        let mut rows = vec![MenuRow {
            label: "New window".into(),
            action: MenuAction::NewWindow(app.key.clone()),
            enabled: app.installed,
        }];

        for window in windows.iter().take(MAX_TITLES) {
            if let Some(handle) = &window.handle {
                let title = if window.title.is_empty() {
                    &app.name
                } else {
                    &window.title
                };

                rows.push(MenuRow {
                    label: title.clone(),
                    action: MenuAction::Window(handle.clone()),
                    enabled: true,
                });
            }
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
        });
        rows.push(MenuRow {
            label: "Close window".into(),
            action: MenuAction::CloseWindow(app.ids.clone()),
            enabled: windows.iter().any(|window| window.active),
        });
        rows.push(MenuRow {
            label: "Quit all".into(),
            action: MenuAction::QuitAll(app.ids.clone()),
            enabled: running,
        });

        let selected = rows.iter().position(|row| row.enabled).unwrap_or(0);

        Self {
            widget,
            key: app.key.clone(),
            rows,
            selected,
            hover: None,
            grab: None,
        }
    }

    /// Popup size including the notch.
    pub fn size(&self) -> (i32, i32) {
        (
            WIDTH + NOTCH,
            self.rows.len() as i32 * ROW_HEIGHT + 2 * PADDING,
        )
    }

    pub fn row_rect(body: Rect, row: usize) -> Rect {
        Rect::new(
            body.x + PADDING,
            body.y + PADDING + row as i32 * ROW_HEIGHT,
            body.width - 2 * PADDING,
            ROW_HEIGHT,
        )
    }

    /// The row under (`x`, `y`) in popup coordinates.
    pub fn row_at(&self, body: Rect, x: i32, y: i32) -> Option<usize> {
        (0..self.rows.len()).find(|&row| Self::row_rect(body, row).contains(x, y))
    }

    /// Moves the selection by `step` rows, skipping disabled ones; stays at the ends.
    fn step(&mut self, step: i32) {
        let mut row = self.selected as i32 + step;

        while (0..self.rows.len() as i32).contains(&row) {
            if self.rows[row as usize].enabled {
                self.selected = row as usize;
                return;
            }

            row += step;
        }
    }
}

impl State {
    /// Opens the menu of app tile `index` on `output`, replacing any rail popup.
    pub fn open_app_menu(&mut self, output: u32, index: usize) {
        let Some(screen) = self.screens.get_mut(&output) else {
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

        menu.grab = self
            .seat
            .wl_seat()
            .cloned()
            .map(|seat| (seat, self.seat.serial()));
        screen.app_menu = Some(menu);
        screen.detail = Some(Detail::AppMenu(index));
        screen.tip_hover = None;
    }
}

impl Screen {
    /// Closes the menu when its tile is gone or replaced; call after the rail changes.
    pub fn check_app_menu(&mut self) {
        let Some(menu) = &self.app_menu else { return };
        let same = self
            .rail
            .as_ref()
            .and_then(|rail| rail.app_at(menu.widget))
            .is_some_and(|app| app.key == menu.key);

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

        let body = popup.bounds();
        let row = position
            .and_then(|(x, y)| menu.row_at(body, x as i32, y as i32))
            .filter(|&row| menu.rows[row].enabled);

        if menu.hover != row {
            menu.hover = row;
            popup.dirty = true;
        }
    }

    /// A key press while the menu is open.
    pub fn app_menu_key(&mut self, key: u32) {
        let Some(menu) = &mut self.app_menu else {
            return;
        };

        match key {
            KEY_UP => menu.step(-1),
            KEY_DOWN => menu.step(1),
            KEY_ENTER | KEY_SPACE => {
                let row = menu.selected;
                self.run_menu_row(row);
                return;
            }
            KEY_ESCAPE | KEY_TAB => {
                self.close_app_menu();
                return;
            }
            _ => return,
        }

        menu.hover = None;

        if let Some(popup) = &mut self.popup {
            popup.dirty = true;
        }
    }

    /// Queues the menu of the keyboard-focused app tile; `false` when focus is elsewhere.
    pub fn menu_for_focus(&mut self) -> bool {
        let Some(index) = self.rail.as_ref().and_then(|rail| rail.focus.current()) else {
            return false;
        };

        if !self.is_app_tile(index) {
            return false;
        }

        self.rail_actions.push(RailAction::OpenMenu(index));

        true
    }

    /// Whether widget `index` is an app tile that can open a menu.
    pub fn is_app_tile(&self, index: usize) -> bool {
        self.rail
            .as_ref()
            .is_some_and(|rail| matches!(rail.widgets[index].kind, Kind::Dock(_)))
    }
}
