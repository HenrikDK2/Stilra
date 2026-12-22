//! StatusNotifier watcher and host on a panel-owned readiness loop.

mod item;
mod watcher;

use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};

use stilra_dbus::{
    Connection, DO_NOT_QUEUE, Kind, Message, NameWatch, OwnedName, Ownership, Proxy, Value,
    own_name,
};

use watcher::{ITEM_REGISTERED, ITEM_UNREGISTERED, NAME, PATH, WATCHER};

pub use item::{Icon, Item, ItemId, Status};
use stilra_dbusmenu::Menu;
pub use stilra_dbusmenu::{Row, Toggle};

struct RegistrationRequest {
    owner: String,
    serial: u32,
    dirty: bool,
}

struct Registration {
    handle: ItemId,
    name: String,
    path: String,
    owner: String,
    pending: Option<u32>,
    dirty: bool,
    item: Option<Item>,
}

impl Registration {
    fn proxy(&self) -> Proxy<'_> {
        Proxy::new(&self.path, item::INTERFACE)
    }

    fn address(&self) -> String {
        format!("{}{}", self.name, self.path)
    }

    fn refresh(&mut self, bus: &mut Connection) -> io::Result<()> {
        if self.pending.is_some() {
            self.dirty = true;
        } else {
            self.pending = Some(bus.send(self.proxy().get_all(&self.owner))?);
        }

        Ok(())
    }
}

struct Lookup {
    serial: u32,
    name: String,
    path: String,
    sender: Option<String>,
}

/// Session tray. Integrate its FD and writable interest with the UI event loop.
///
/// ```no_run
/// let mut tray = stilra_tray::Tray::connect().unwrap();
/// // After the FD signals readiness:
/// if tray.dispatch().unwrap() {
///     for item in tray.items() {
///         println!("{}", item.title);
///     }
/// }
/// ```
pub struct Tray {
    bus: Connection,
    watcher_name: OwnedName,
    watcher_owner: NameWatch,
    host_name: String,
    registrations: Vec<Registration>,
    lookups: Vec<Lookup>,
    next_id: ItemId,
    snapshot: Option<RegistrationRequest>,
    menu: Option<(ItemId, Menu)>,
    activation: Option<Activation>,
}

/// The last primary click, until the item takes it.
struct Activation {
    id: ItemId,
    owner: String,
    serial: u32,
    refused: bool,
}

impl Tray {
    /// Open a session tray only when the process belongs to a Stilra session.
    pub fn connect() -> io::Result<Self> {
        if !stilra_log::in_session() {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "outside Stilra session",
            ));
        }

        let mut bus = Connection::session()?;
        let watcher_name = own_name(&mut bus, NAME, DO_NOT_QUEUE)?;
        let watcher_owner = NameWatch::name(&mut bus, NAME)?;
        let host_name = format!("org.kde.StatusNotifierHost-{}", std::process::id());
        bus.request_name(&host_name, DO_NOT_QUEUE)?;

        for interface in [NAME, item::INTERFACE] {
            bus.add_match(&format!("type='signal',interface='{interface}'"))?;
        }

        Proxy::new("", item::INTERFACE).watch_properties(&mut bus)?;

        Menu::subscribe(&mut bus)?;

        Ok(Self {
            bus,
            watcher_name,
            watcher_owner,
            host_name,
            registrations: Vec::new(),
            lookups: Vec::new(),
            next_id: 0,
            snapshot: None,
            menu: None,
            activation: None,
        })
    }

    pub fn wants_write(&self) -> bool {
        self.bus.wants_write()
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.registrations
            .iter()
            .filter_map(|entry| entry.item.as_ref())
    }

    pub fn dispatch(&mut self) -> io::Result<bool> {
        let mut changed = false;

        for message in self.bus.poll_read_packed()? {
            changed |= self.handle(&message)?;
        }

        self.bus.flush()?;

        Ok(changed)
    }

    /// Clicks an item. `token` lets its app bring a window forward; an app that does not know
    /// the method answers with an error, which says nothing about the click.
    pub fn activate(
        &mut self,
        id: ItemId,
        (x, y): (i32, i32),
        secondary: bool,
        token: Option<&str>,
    ) -> io::Result<()> {
        if let Some(token) = token {
            self.item_call(
                id,
                "ProvideXdgActivationToken",
                vec![Value::String(token.into())],
            )?;
        }

        let position = vec![Value::I32(x), Value::I32(y)];
        self.activation = None;

        if secondary {
            self.item_call(id, "SecondaryActivate", position)?;
            return Ok(());
        }

        if let Some((serial, owner)) = self.item_call(id, "Activate", position)? {
            self.activation = Some(Activation {
                id,
                owner,
                serial,
                refused: false,
            });
        }

        Ok(())
    }

    /// The item whose app refused the last primary click, usually because it has only a menu.
    pub fn refused(&self) -> Option<ItemId> {
        self.activation
            .as_ref()
            .filter(|click| click.refused)
            .map(|click| click.id)
    }

    pub fn scroll(&mut self, id: ItemId, delta: i32, horizontal: bool) -> io::Result<()> {
        self.item_call(
            id,
            "Scroll",
            vec![
                Value::I32(delta),
                Value::String(if horizontal { "horizontal" } else { "vertical" }.into()),
            ],
        )
        .map(drop)
    }

    pub fn context_menu(&mut self, id: ItemId, x: i32, y: i32) -> io::Result<()> {
        self.item_call(id, "ContextMenu", vec![Value::I32(x), Value::I32(y)])
            .map(drop)
    }

    /// The serial and receiver of the call, or `None` when the item is gone.
    fn item_call(
        &mut self,
        id: ItemId,
        method: &str,
        body: Vec<Value>,
    ) -> io::Result<Option<(u32, String)>> {
        let Some(entry) = self.registrations.iter().find(|entry| entry.handle == id) else {
            return Ok(None);
        };

        let serial = self
            .bus
            .send(entry.proxy().call(&entry.owner, method, body))?;

        Ok(Some((serial, entry.owner.clone())))
    }

    pub fn open_menu(&mut self, id: ItemId) -> io::Result<bool> {
        let Some(entry) = self.registrations.iter().find(|entry| entry.handle == id) else {
            return Ok(false);
        };

        let Some(path) = entry.item.as_ref().and_then(|item| item.menu.as_deref()) else {
            return Ok(false);
        };

        let mut menu = Menu::new(&entry.owner, path);
        menu.show(&mut self.bus, 0)?;
        self.menu = Some((id, menu));

        Ok(true)
    }

    pub fn menu_rows(&self, id: ItemId) -> Option<(u64, &[Row])> {
        let (owner, menu) = self.menu.as_ref()?;
        (*owner == id && menu.revision() != 0).then(|| (menu.revision(), menu.rows()))
    }

    pub fn menu_item(&self) -> Option<ItemId> {
        self.menu.as_ref().map(|(id, _)| *id)
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    pub fn show_page(&mut self, id: ItemId, page: i32) -> io::Result<()> {
        if let Some((owner, menu)) = &mut self.menu
            && *owner == id
        {
            menu.show(&mut self.bus, page)?;
        }

        Ok(())
    }

    pub fn click(&mut self, id: ItemId, row: i32, time: u32) -> io::Result<()> {
        if let Some((owner, menu)) = &self.menu
            && *owner == id
        {
            menu.click(&mut self.bus, row, time)?;
        }

        Ok(())
    }
}

impl AsFd for Tray {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.bus.as_fd()
    }
}

#[path = "events.rs"]
mod events;

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_dbus::Proxy;

    #[test]
    fn test_context_menu_encoding() {
        let proxy = Proxy::new("/StatusNotifierItem", item::INTERFACE);
        let msg = proxy.call(":1.1", "ContextMenu", vec![Value::I32(10), Value::I32(20)]);
        assert_eq!(msg.member.as_deref(), Some("ContextMenu"));
        assert_eq!(msg.interface.as_deref(), Some(item::INTERFACE));
        assert_eq!(msg.path.as_deref(), Some("/StatusNotifierItem"));
        assert_eq!(msg.body, vec![Value::I32(10), Value::I32(20)]);
    }
}
