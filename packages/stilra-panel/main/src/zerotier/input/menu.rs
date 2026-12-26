//! The context menu of a member row: Rename, Reset name, Copy virtual IP.
//! It is painted inside the popup, over the list, and closes on any other click.
use super::{Command, Effect, Hit, Page, Snapshot, View};
use panel_system::zerotier::Source;
use stilra_ui::{
    Rect,
    widgets::{Menu, MenuAction, PopupItem},
};

const RENAME: u32 = 60;
const MENU_KEY: u32 = 127;
const F10: u32 = 68;
const COUNT: usize = 3;

pub(in crate::zerotier) struct RowMenu {
    id: String,
    address: Option<String>,
    reset: bool,
    pub(in crate::zerotier) at: (i32, i32),
    pub(in crate::zerotier) view: Menu,
    pub(in crate::zerotier) area: Rect,
    armed: bool,
}

impl RowMenu {
    pub(in crate::zerotier) const COUNT: usize = COUNT;

    pub(in crate::zerotier) fn id(&self) -> &str {
        &self.id
    }

    pub(in crate::zerotier) fn rows(&self) -> impl Fn(usize) -> PopupItem<'static> + use<> {
        items(self.reset, self.address.is_some())
    }
}

fn items(reset: bool, copy: bool) -> impl Fn(usize) -> PopupItem<'static> {
    move |index| match index {
        0 => PopupItem::new("Rename").shortcut("F2"),
        1 => PopupItem::new("Reset name").enabled(reset),
        _ => PopupItem::new("Copy virtual IP").section().enabled(copy),
    }
}

impl View {
    /// The device a hit belongs to: a row, or the address inside one.
    fn member_of(&self, hit: &Hit) -> Option<String> {
        let row = |rect: Rect| {
            self.targets.iter().find_map(|(r, h)| match h {
                Hit::Open(Page::Details(_, Some(id)))
                    if r.contains(rect.center().0, rect.center().1) =>
                {
                    Some(id.clone())
                }
                _ => None,
            })
        };
        match hit {
            Hit::Open(Page::Details(_, Some(id))) => Some(id.clone()),
            Hit::Copy(..) => row(self.targets.iter().find(|(_, h)| h == hit)?.0),
            _ => None,
        }
    }

    pub(super) fn member_at(&self, x: i32, y: i32) -> Option<String> {
        if !self.viewport.contains(x, y) {
            return None;
        }
        self.targets.iter().find_map(|(rect, hit)| match hit {
            Hit::Open(Page::Details(_, Some(id))) if rect.contains(x, y) => Some(id.clone()),
            _ => None,
        })
    }

    pub(super) fn open_menu(&mut self, id: String, at: (i32, i32), data: &Snapshot) {
        let Some(peer) = self.peer(data, &id) else {
            return;
        };
        self.menu = Some(RowMenu {
            reset: peer.name.source == Source::Nickname,
            address: peer.addresses.first().cloned(),
            id,
            at,
            view: Menu::popup().quiet_focus(),
            area: Rect::default(),
            armed: false,
        });
        self.pressed = None;
    }

    /// F2 and the menu key act on the row the pointer is over or the keyboard is on.
    pub(super) fn row_key(
        &mut self,
        key: u32,
        shift: bool,
        hovered: Option<Hit>,
        data: &Snapshot,
    ) -> bool {
        let rename = key == RENAME;
        if !rename && key != MENU_KEY && !(key == F10 && shift) {
            return false;
        }
        let Some(id) = hovered
            .or_else(|| self.focus.clone())
            .and_then(|hit| self.member_of(&hit))
        else {
            return false;
        };
        if rename {
            self.start_rename(&id, data);
        } else if let Some((rect, _)) = self
            .targets
            .iter()
            .find(|(_, h)| matches!(h, Hit::Open(Page::Details(_, Some(open))) if *open == id))
        {
            self.open_menu(id, (rect.x + 150, rect.y), data);
        }
        true
    }

    pub(super) fn menu_pointer(
        &mut self,
        at: (i32, i32),
        press: Option<bool>,
        data: &Snapshot,
    ) -> Option<Effect> {
        let menu = self.menu.as_mut()?;
        let items = menu.rows();
        let row = |menu: &RowMenu, index| menu.view.popup_row(menu.area, index, &items);
        let hit = (0..COUNT).find(|&i| row(menu, i).contains(at.0, at.1));
        let over = hit.filter(|&i| items(i).enabled);
        match press {
            None => {
                menu.view.hover_popup(menu.area, Some(at), COUNT, &items);
            }
            Some(true) if menu.area.contains(at.0, at.1) => menu.armed = true,
            Some(true) => self.menu = None,
            Some(false) if std::mem::take(&mut menu.armed) => {
                if let Some(index) = over {
                    return self.activate_menu(index, data);
                }
            }
            Some(false) => {}
        }
        None
    }

    pub(super) fn menu_key(&mut self, key: u32, data: &Snapshot) -> Option<Effect> {
        let menu = self.menu.as_mut()?;
        let items = menu.rows();
        match menu.view.key_popup(menu.area, key, COUNT, &items) {
            MenuAction::Activate(index) => return self.activate_menu(index, data),
            MenuAction::Close => self.menu = None,
            _ => {}
        }
        None
    }

    pub(super) fn check_menu(&mut self, data: &Snapshot) {
        if let Some(menu) = &self.menu
            && self.peer(data, &menu.id).is_none_or(|peer| {
                peer.addresses.first() != menu.address.as_ref()
                    || menu.reset != (peer.name.source == Source::Nickname)
            })
        {
            self.menu = None;
        }
    }

    fn activate_menu(&mut self, index: usize, data: &Snapshot) -> Option<Effect> {
        self.check_menu(data);
        let menu = self.menu.take()?;
        match index {
            0 => {
                self.start_rename(&menu.id, data);
                None
            }
            1 => Some(Effect::Command(Command::Nickname(menu.id, None))),
            _ => {
                let address = menu.address?;
                let (_, hit) = self.targets.iter().find(|(_, h)| {
                    matches!(h, Hit::Copy(_, value) if *value == address)
                        && self.member_of(h).as_ref() == Some(&menu.id)
                })?;
                self.focus = Some(hit.clone());
                Some(Effect::Copy(address))
            }
        }
    }
}
