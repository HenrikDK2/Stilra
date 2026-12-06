//! Tray placement, visibility and menu presentation.

use crate::{
    Content, Screen, State,
    app_menu::{AppMenu, MenuRow},
    popup::Detail,
    widgets::{Kind, Rail},
};

use stilra_tray::{Item, ItemId, Status, Tray};
use stilra_ui::{Rect, widgets::Menu};
use stilra_wlclient::{BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, PointerEvent};

pub const SLOTS: usize = 64;
const PITCH: i32 = 29;
const ROW_HEIGHT: i32 = 28;
const PADDING: i32 = 6;

#[path = "tray_menu.rs"]
mod menu;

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
    fn tray_start(&self) -> usize {
        self.plan.numbers.len() + self.plan.apps.len()
    }

    pub(crate) fn place_tray(&mut self) {
        let start = self.tray_start();
        let slots = &mut self.widgets[start..start + SLOTS];
        let count = slots
            .iter()
            .take_while(|slot| matches!(slot.kind, Kind::Tray(_)))
            .count();
        self.tray_top = self.status.y - count.div_ceil(2) as i32 * PITCH;

        for (index, slot) in slots.iter_mut().take(count).enumerate() {
            let x = if index % 2 == 0 { 8 } else { 37 };
            let y = self.tray_top + index as i32 / 2 * PITCH;
            slot.rect = Rect::new(x, y, 27, 27);
        }
    }

    fn show_tray(&mut self, items: &[Option<ItemId>; SLOTS]) -> bool {
        let start = self.tray_start();
        let mut changed = false;

        for (offset, item) in items.iter().enumerate() {
            let index = start + offset;
            let kind = item.map_or(Kind::Hidden, Kind::Tray);

            if self.widgets[index].kind != kind {
                self.widgets[index].kind = kind;
                self.pointer.forget(index);
                self.focus.forget(index);
                changed = true;
            }
        }

        if changed {
            self.place_tray();
            self.reposition_live();
            self.fit_dock();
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
        let available = (rail.status.y - 100).max(0) as usize / PITCH as usize * 2;
        let items = content
            .services
            .tray
            .iter()
            .flat_map(Tray::items)
            .filter(|item| {
                item.status != Status::Passive && !content.config.tray_hidden.contains(&item.id)
            });

        for (slot, item) in ids.iter_mut().take(available).zip(items) {
            *slot = Some(item.handle);
        }

        if rail.show_tray(&ids) {
            self.dirty[0] = true;
            self.close_tip();
            self.tip_hover = None;
            self.tip_arm = true;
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
                    && [&item.icon, &item.attention, &item.overlay]
                        .into_iter()
                        .any(|icon| icon.names().any(|key| key == name))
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
            PointerEvent::Scroll { vertical } => {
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

                if button == BUTTON_RIGHT || (button == BUTTON_LEFT && item_is_menu) {
                    if tray.open_menu(id)? {
                        self.app_menu = Some(AppMenu {
                            widget: index,
                            key: String::new(),
                            rows: Vec::new(),
                            view: menu_view(&[]),
                            grab: seat.cloned().map(|seat| (seat, serial)),
                            tray: Some((id, Vec::new())),
                            tray_revision: 0,
                        });
                        self.detail = Some(Detail::AppMenu(index));
                        self.tip_hover = None;
                    }
                } else {
                    tray.activate(id, x, y, button == BUTTON_MIDDLE)?;
                }
            }
            Command::Scroll(id, delta) => tray.scroll(id, delta, false)?,
            Command::Menu(MenuAction::Click(id, row)) => tray.click(id, row, 0)?,
            Command::Menu(MenuAction::Page(id, page)) => {
                let Some((_, parents)) = self.app_menu.as_mut().and_then(|menu| menu.tray.as_mut())
                else {
                    return Ok(());
                };

                if let Some(page) = page {
                    parents.push(page);
                } else {
                    parents.pop();
                }

                tray.show_page(id, parents.last().copied().unwrap_or(0))?;
            }
        }

        Ok(())
    }
}

fn tooltip(item: &Item) -> (&str, &str) {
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
        separator: false,
    }
}

fn menu_view(rows: &[MenuRow]) -> Menu {
    Menu::actions(rows.len(), |index| rows[index].enabled)
        .row_height(ROW_HEIGHT)
        .padding(PADDING)
}
