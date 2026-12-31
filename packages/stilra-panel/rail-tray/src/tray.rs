//! Tray placement, visibility and menu presentation.

use crate::{
    app_menu::{AppMenu, MenuRow},
    widgets::{Kind, Rail},
};

use stilra_tray::{Item, ItemId, Tray};
use stilra_ui::widgets::Menu;
use stilra_wlclient::{BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, PointerEvent};

pub const SLOTS: usize = 64;

pub mod click;
pub mod menu;
pub mod pointer;
pub mod preferences;
pub mod settings;

pub use click::{Click, make_tray_menu};
pub use menu::{TrayMenuRefresh, refresh_tray_menu};
pub use pointer::{
    Gesture, Press, TrayReorderHost, cancel_tray_press, gesture, reorder_tray_pointer, tray_hit,
};
pub use settings::has_entries;

/// Tray state of one output: the held icon, tooltips and commands waiting for the main loop.
#[derive(Default)]
pub struct Icons {
    pub commands: Vec<Command>,
    pub input: Input,
    /// Title and description of each icon's tooltip.
    pub tips: Vec<Tip>,
}

/// The tooltip text of one tray icon.
pub struct Tip {
    pub id: ItemId,
    pub title: String,
    pub description: String,
}

/// The primary button on a tray icon: held, then the click its app may still refuse.
#[derive(Default)]
pub struct Input {
    pub press: Option<Press>,
    pub click: Option<Click>,
}

#[derive(Clone, Copy)]
pub enum MenuAction {
    Page(ItemId, Option<i32>),
    Click(ItemId, i32),
}

pub struct MenuIcon {
    pub name: String,
    pub pixels: Option<stilra_icons_pixels::PixelIcon>,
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
    #[inline]
    pub fn tray_start(&self) -> usize {
        self.plan.numbers.len() + self.plan.apps.len()
    }

    pub fn tray_index(&self, id: ItemId) -> Option<usize> {
        self.widgets
            .iter()
            .position(|widget| widget.kind == Kind::Tray(id))
    }

    /// Rebuild with the same item identities before transferring keyboard focus.
    pub fn inherit_tray(&mut self, old: &Rail) {
        let start = old.tray_start();
        let items = std::array::from_fn(|i| match old.widgets[start + i].kind {
            Kind::Tray(id) => Some(id),
            _ => None,
        });
        if self.show_tray(&items) {
            self.layout_indicators();
        }
    }

    pub fn show_tray(&mut self, items: &[Option<ItemId>; SLOTS]) -> bool {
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

    /// Updates tray slots from the visible items list, returning `true` if any slot changed.
    pub fn sync_tray_slots(&mut self, tray: Option<&Tray>, config: &panel_session::Config) -> bool {
        let mut ids = [None; SLOTS];
        let items = preferences::visible_items(tray, config);

        for (slot, item) in ids.iter_mut().zip(items) {
            *slot = Some(item.handle);
        }

        self.show_tray(&ids)
    }
}

impl Icons {
    pub fn push_pointer(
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
                    self.commands.push(Command::Button {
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
                    self.commands
                        .push(Command::Scroll(id, (-vertical * 12.).round() as i32));
                }

                true
            }
            _ => false,
        }
    }

    pub fn tip_for(&self, rail: Option<&Rail>, index: usize) -> Option<(&str, &str)> {
        let Kind::Tray(id) = rail?.widgets.get(index)?.kind else {
            return None;
        };

        let tip = self.tips.iter().find(|tip| tip.id == id)?;

        Some((&tip.title, &tip.description))
    }

    pub fn refresh_tips(&mut self, tray: Option<&Tray>) {
        self.tips.clear();

        for item in tray.into_iter().flat_map(Tray::items) {
            let (title, description) = tooltip(item);
            self.tips.push(Tip {
                id: item.handle,
                title: title.into(),
                description: description.into(),
            });
        }
    }

    /// Executes a tray command; returns `Some(Click)` when the host should open a tray menu for it.
    pub fn run_command(
        &mut self,
        rail: Option<&Rail>,
        app_menu: &mut Option<AppMenu>,
        tray: &mut Tray,
        command: Command,
    ) -> std::io::Result<Option<Click>> {
        match command {
            Command::Button { button, click } => {
                self.input.click = None;
                let menu_only = click.menu_only(tray);

                match gesture(button, menu_only, || tray.open_menu(click.id))? {
                    Gesture::Menu => return Ok(Some(click)),
                    Gesture::Context => tray.context_menu(click.id, click.x, click.y)?,
                    Gesture::Activate => self.activate_tray(tray, click, None)?,
                }
            }
            Command::Activate(click, token) => self.activate_tray(tray, click, token.as_deref())?,
            Command::Refused(mut click) => {
                // Other icons can come and go before the app answers.
                let Some(index) = rail.and_then(|rail| rail.tray_index(click.id)) else {
                    return Ok(None);
                };
                click.index = index;

                if tray.open_menu(click.id)? {
                    return Ok(Some(click));
                }
                tray.context_menu(click.id, click.x, click.y)?;
            }
            Command::Scroll(id, delta) => tray.scroll(id, delta, false)?,
            Command::Menu(MenuAction::Click(id, row)) => tray.click(id, row, 0)?,
            Command::Menu(MenuAction::Page(id, page)) => {
                let Some(menu) = app_menu else {
                    return Ok(None);
                };
                let Some((item, parents)) = &mut menu.tray else {
                    return Ok(None);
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

        Ok(None)
    }
}

/// Marks rail widgets whose tray item uses icon `name` as dirty.
pub fn invalidate_tray_icons(
    rail: Option<&Rail>,
    dirty: &mut [bool],
    name: &str,
    tray: Option<&Tray>,
) {
    if let Some(rail) = rail {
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
                dirty[index + 1] = true;
            }
        }
    }
}

/// A tray tooltip only when the item says more than its name: "Steam" over the
/// Steam icon tells nothing.
pub fn tooltip(item: &Item) -> (&str, &str) {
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

pub(crate) fn menu_row(label: String, action: MenuAction) -> MenuRow {
    MenuRow {
        label,
        action: crate::app_menu::MenuAction::Tray(action),
        enabled: true,
        icon: None,
        symbol: Some(stilra_ui::IconKind::ChevronLeft),
        separator: false,
    }
}

pub(crate) fn menu_view(rows: &[MenuRow]) -> Menu {
    Menu::actions(rows.len(), |index| rows[index].enabled).frosted()
}
