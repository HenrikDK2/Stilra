//! Tray placement, visibility and menu presentation.

use crate::{
    Content, Screen, State,
    app_menu::{AppMenu, MenuRow},
    popup::Detail,
    widgets::{Kind, Rail},
};

use stilra_tray::{Item, ItemId, Tray};
use stilra_ui::widgets::Menu;
use stilra_wlclient::{BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, PointerEvent};

pub const SLOTS: usize = 64;

#[path = "tray_menu.rs"]
mod menu;
#[path = "tray_pointer.rs"]
mod pointer;
pub(crate) use pointer::Press;
#[path = "tray_preferences.rs"]
pub(crate) mod preferences;
#[path = "tray_settings.rs"]
mod settings;
pub(crate) use settings::has_entries;

#[derive(Clone, Copy)]
pub enum MenuAction {
    Page(ItemId, Option<i32>),
    Click(ItemId, i32),
}

pub struct MenuIcon {
    pub name: String,
    pub pixels: Option<stilra_icons::PixelIcon>,
}

pub enum Command {
    Button {
        id: ItemId,
        index: usize,
        button: u32,
        x: i32,
        y: i32,
        serial: u32,
    },
    Scroll(ItemId, i32),
    Menu(MenuAction),
}

impl Rail {
    pub(crate) fn tray_start(&self) -> usize {
        self.plan.numbers.len() + self.plan.apps.len()
    }

    fn show_tray(&mut self, items: &[Option<ItemId>; SLOTS]) -> bool {
        let start = self.tray_start();
        let mut changed = false;

        for (offset, item) in items.iter().enumerate() {
            let index = start + offset;
            let kind = item.map_or(Kind::Hidden, Kind::Tray);

            if self.widgets[index].kind != kind {
                self.widgets[index].kind = kind;
                self.forget_pointer(index);
                self.focus.forget(index);
                changed = true;
            }
        }

        changed
    }
}

impl State {
    pub(crate) fn sync_tray(&mut self, content: &Content) {
        for (_, screen) in self.screens.iter_mut() {
            screen.layout_tray(content);
            screen.refresh_tray(content.services.tray.as_ref());
        }
    }

    pub(crate) fn apply_tray_commands(&mut self, services: &mut crate::services::Services) {
        for (_, screen) in self.screens.iter_mut() {
            let commands = std::mem::take(&mut screen.tray_commands);

            if let Some(tray) = &mut services.tray {
                for command in commands {
                    if screen
                        .tray_command(tray, self.seat.wl_seat(), command)
                        .is_err()
                    {
                        services.tray = None;
                        screen.close_app_menu();
                        break;
                    }
                }
            }
        }
    }
}

impl Screen {
    pub(crate) fn layout_tray(&mut self, content: &Content) {
        let Some(rail) = &mut self.rail else {
            return;
        };

        let mut ids = [None; SLOTS];
        let items = preferences::visible_items(content.services.tray.as_ref(), &content.config);

        for (slot, item) in ids.iter_mut().zip(items) {
            *slot = Some(item.handle);
        }

        if rail.show_tray(&ids) {
            if let Some(damage) = rail.layout_indicators() {
                self.damage_indicators(damage);
            } else {
                self.tip_hovered(None);
            }

            self.cancel_tray_press();
            self.check_app_menu();
        }
    }

    pub(crate) fn invalidate_tray_icon(&mut self, name: &str, tray: Option<&Tray>) {
        if let Some(rail) = &self.rail {
            for (index, widget) in rail.widgets.iter().enumerate() {
                if let Kind::Tray(id) = widget.kind
                    && let Some(item) = tray
                        .into_iter()
                        .flat_map(Tray::items)
                        .find(|item| item.handle == id)
                    && (item.id == name
                        || [&item.icon, &item.attention, &item.overlay]
                            .into_iter()
                            .any(|icon| {
                                icon.names()
                                    .chain(icon.symbolic_names())
                                    .any(|key| key == name)
                            }))
                {
                    self.dirty[index + 1] = true;
                }
            }
        }

        if self.app_menu.as_ref().is_some_and(|menu| {
            menu.rows
                .iter()
                .any(|row| row.icon.as_ref().is_some_and(|icon| icon.name == name))
        }) && let Some(popup) = &mut self.popup
        {
            popup.dirty = true;
        }
    }

    pub(crate) fn tray_pointer(
        &mut self,
        id: ItemId,
        index: usize,
        serial: u32,
        event: PointerEvent,
    ) -> bool {
        match event {
            PointerEvent::Button {
                button: button @ (BUTTON_LEFT | BUTTON_MIDDLE | BUTTON_RIGHT),
                pressed,
                x,
                y,
            } => {
                if pressed {
                    self.tray_commands.push(Command::Button {
                        id,
                        index,
                        button,
                        x: x as i32,
                        y: y as i32,
                        serial,
                    });
                }

                true
            }
            PointerEvent::Scroll { vertical, .. } => {
                if vertical != 0. {
                    self.tray_commands
                        .push(Command::Scroll(id, (-vertical * 12.).round() as i32));
                }

                true
            }
            _ => false,
        }
    }

    pub(crate) fn tray_tip(&self, index: usize) -> Option<(&str, &str)> {
        let Kind::Tray(id) = self.rail.as_ref()?.widgets.get(index)?.kind else {
            return None;
        };

        let (_, title, description) = self.tray_tips.iter().find(|(handle, _, _)| *handle == id)?;

        Some((title, description))
    }

    fn refresh_tray(&mut self, tray: Option<&Tray>) {
        self.tray_tips.clear();

        for item in tray.into_iter().flat_map(Tray::items) {
            let (title, description) = tooltip(item);
            self.tray_tips
                .push((item.handle, title.into(), description.into()));
        }

        if let Some(rail) = &self.rail {
            for (index, widget) in rail.widgets.iter().enumerate() {
                if matches!(widget.kind, Kind::Tray(_)) {
                    self.dirty[index + 1] = true;
                }
            }
        }

        self.refresh_tray_menu(tray);
    }

    fn tray_command(
        &mut self,
        tray: &mut Tray,
        seat: Option<&wayland_client::protocol::wl_seat::WlSeat>,
        command: Command,
    ) -> std::io::Result<()> {
        match command {
            Command::Button {
                id,
                index,
                button,
                x,
                y,
                serial,
            } => {
                let item_is_menu = tray
                    .items()
                    .find(|item| item.handle == id)
                    .is_some_and(|item| item.item_is_menu);

                match gesture(button, item_is_menu, || tray.open_menu(id))? {
                    Gesture::Menu => {
                        let mut menu = AppMenu::with_rows(index, Vec::new());
                        menu.grab = seat.cloned().map(|seat| (seat, serial));
                        menu.tray = Some((id, Vec::new()));
                        self.app_menu = Some(menu);
                        self.detail = Some(Detail::AppMenu(index));
                        self.tip_hover = None;
                    }
                    Gesture::Context => tray.context_menu(id, x, y)?,
                    Gesture::Activate => tray.activate(id, x, y, button == BUTTON_MIDDLE)?,
                }
            }
            Command::Scroll(id, delta) => tray.scroll(id, delta, false)?,
            Command::Menu(MenuAction::Click(id, row)) => tray.click(id, row, 0)?,
            Command::Menu(MenuAction::Page(id, page)) => {
                let Some(menu) = &mut self.app_menu else {
                    return Ok(());
                };
                let Some((item, parents)) = &mut menu.tray else {
                    return Ok(());
                };
                if *item == id {
                    if let Some(page) = menu::navigate(parents, menu.stack.parents(), page) {
                        tray.show_page(id, page)?;
                    } else {
                        menu.stack.opening = None;
                    }
                }
            }
        }

        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Gesture {
    Menu,
    Context,
    Activate,
}

fn gesture(
    button: u32,
    menu_only: bool,
    open: impl FnOnce() -> std::io::Result<bool>,
) -> std::io::Result<Gesture> {
    if button != BUTTON_RIGHT && !(button == BUTTON_LEFT && menu_only) {
        return Ok(Gesture::Activate);
    }
    Ok(if open()? {
        Gesture::Menu
    } else {
        Gesture::Context
    })
}

/// A tray tooltip only when the item says more than its name: "Steam" over the
/// Steam icon tells nothing.
fn tooltip(item: &Item) -> (&str, &str) {
    if item.tooltip.1.trim().is_empty() {
        return ("", "");
    }

    let title = if !item.tooltip.0.is_empty() {
        &item.tooltip.0
    } else if !item.title.is_empty() {
        &item.title
    } else {
        &item.id
    };

    (title, &item.tooltip.1)
}

fn menu_row(label: String, action: MenuAction) -> MenuRow {
    MenuRow {
        label,
        action: crate::app_menu::MenuAction::Tray(action),
        enabled: true,
        icon: None,
        symbol: Some(stilra_ui::IconKind::ChevronLeft),
        separator: false,
    }
}

fn menu_view(rows: &[MenuRow]) -> Menu {
    Menu::actions(rows.len(), |index| rows[index].enabled).frosted()
}

#[test]
fn menu_gestures_share_the_context_menu_fallback() {
    for (button, menu_only) in [(BUTTON_LEFT, true), (BUTTON_RIGHT, false)] {
        assert_eq!(
            gesture(button, menu_only, || Ok(false)).unwrap(),
            Gesture::Context
        );
        assert_eq!(
            gesture(button, menu_only, || Ok(true)).unwrap(),
            Gesture::Menu
        );
        assert!(
            gesture(button, menu_only, || Err(
                std::io::ErrorKind::BrokenPipe.into()
            ))
            .is_err()
        );
    }
    for (button, menu_only) in [(BUTTON_LEFT, false), (BUTTON_MIDDLE, true)] {
        assert_eq!(
            gesture(button, menu_only, || panic!()).unwrap(),
            Gesture::Activate
        );
    }
}
