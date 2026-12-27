//! Tray placement, visibility and menu presentation.

use crate::{
    Content, Screen, State,
    dashboard::popup::Detail,
    rail::app_menu::{AppMenu, MenuRow},
    rail::widgets::{Kind, Rail},
};

use stilra_tray::{Item, ItemId, Tray};
use stilra_ui::widgets::Menu;
use stilra_wlclient::{BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, PointerEvent};

pub const SLOTS: usize = 64;

mod menu;
mod pointer;
use pointer::Press;
use pointer::{Gesture, gesture};
mod click;
pub(crate) use click::Click;

/// Tray state of one output: the held icon, tooltips and commands waiting for the main loop.
#[derive(Default)]
pub(crate) struct Icons {
    pub(crate) commands: Vec<Command>,
    pub(crate) input: Input,
    /// Title and description of each icon's tooltip.
    tips: Vec<(ItemId, String, String)>,
}

/// The primary button on a tray icon: held, then the click its app may still refuse.
#[derive(Default)]
pub(crate) struct Input {
    press: Option<Press>,
    click: Option<Click>,
}
pub(crate) mod preferences;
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
        button: u32,
        click: Click,
    },
    /// A click the app gets, with the token it may bring a window forward with.
    Activate(Click, Option<String>),
    /// The app refused the click.
    Refused(Click),
    Scroll(ItemId, i32),
    Menu(MenuAction),
}

impl Rail {
    pub(crate) fn tray_start(&self) -> usize {
        self.plan.numbers.len() + self.plan.apps.len()
    }

    /// Rebuild with the same item identities before transferring keyboard focus.
    pub(crate) fn inherit_tray(&mut self, old: &Rail) {
        let start = old.tray_start();
        let items = std::array::from_fn(|i| match old.widgets[start + i].kind {
            Kind::Tray(id) => Some(id),
            _ => None,
        });
        if self.show_tray(&items) {
            self.layout_indicators();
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

    pub(crate) fn apply_tray_commands(&mut self, services: &mut crate::status::services::Services) {
        let focus = self.activation.as_ref().zip(self.seat.wl_seat());

        for (output, screen) in self.screens.iter_mut() {
            let commands = std::mem::take(&mut screen.tray.commands);

            if let Some(tray) = &mut services.tray {
                for command in commands {
                    let command = match focus {
                        Some(focus) => screen.ask_for_token(tray, (output, focus), command),
                        None => Some(command),
                    };

                    if let Some(command) = command
                        && let Err(error) = screen.tray_command(tray, self.seat.wl_seat(), command)
                    {
                        stilra_log::warn!("action", "tray command failed: {error}");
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
                    self.tray.commands.push(Command::Button {
                        button,
                        click: Click {
                            id,
                            index,
                            x: x as i32,
                            y: y as i32,
                            serial,
                            secondary: button == BUTTON_MIDDLE,
                        },
                    });
                }

                true
            }
            PointerEvent::Scroll { vertical, .. } => {
                if vertical != 0. {
                    self.tray
                        .commands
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

        let (_, title, description) = self.tray.tips.iter().find(|(handle, _, _)| *handle == id)?;

        Some((title, description))
    }

    fn refresh_tray(&mut self, tray: Option<&Tray>) {
        self.tray.tips.clear();

        for item in tray.into_iter().flat_map(Tray::items) {
            let (title, description) = tooltip(item);
            self.tray
                .tips
                .push((item.handle, title.into(), description.into()));
        }

        if let Some(rail) = &self.rail {
            for (index, widget) in rail.widgets.iter().enumerate() {
                if matches!(widget.kind, Kind::Tray(_)) {
                    self.dirty[index + 1] = true;
                }
            }
        }

        self.note_refused_click(tray);
        self.refresh_tray_menu(tray);
    }

    fn tray_command(
        &mut self,
        tray: &mut Tray,
        seat: Option<&wayland_client::protocol::wl_seat::WlSeat>,
        command: Command,
    ) -> std::io::Result<()> {
        match command {
            Command::Button { button, click } => {
                self.tray.input.click = None;
                let menu_only = click.menu_only(tray);

                match gesture(button, menu_only, || tray.open_menu(click.id))? {
                    Gesture::Menu => self.show_tray_menu(&click, seat),
                    Gesture::Context => tray.context_menu(click.id, click.x, click.y)?,
                    Gesture::Activate => self.activate_tray(tray, click, None)?,
                }
            }
            Command::Activate(click, token) => self.activate_tray(tray, click, token.as_deref())?,
            Command::Refused(mut click) => {
                // Other icons can come and go before the app answers.
                let Some(index) = self.tray_index(click.id) else {
                    return Ok(());
                };
                click.index = index;

                if tray.open_menu(click.id)? {
                    self.show_tray_menu(&click, seat);
                } else {
                    tray.context_menu(click.id, click.x, click.y)?;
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
        action: crate::rail::app_menu::MenuAction::Tray(action),
        enabled: true,
        icon: None,
        symbol: Some(stilra_ui::IconKind::ChevronLeft),
        separator: false,
    }
}

fn menu_view(rows: &[MenuRow]) -> Menu {
    Menu::actions(rows.len(), |index| rows[index].enabled).frosted()
}
