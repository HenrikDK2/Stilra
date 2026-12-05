//! Caller check: impl.portal calls only from the frontend's unique name.
//!
//! The owner of `org.freedesktop.portal.Desktop` is followed with a `NameWatch`.
//! Unknown owner: deny all.
use crate::bus::Bus;
use std::io;
use stilra_dbus::{Message, NameWatch};

pub const FRONTEND_NAME: &str = "org.freedesktop.portal.Desktop";
pub const ACCESS_DENIED: &str = "org.freedesktop.DBus.Error.AccessDenied";

pub struct Frontend {
    watch: NameWatch,
}

/// What a bus message did to the frontend owner.
pub enum OwnerChange {
    None,
    /// The previous owner (if any) is gone; its sessions must end.
    Replaced,
}

impl Frontend {
    /// Subscribes to owner changes, then asks for the current owner.
    pub fn watch(bus: &mut Bus) -> io::Result<Self> {
        let watch = NameWatch::name(bus.connection_mut(), FRONTEND_NAME)?;

        Ok(Self { watch })
    }

    pub fn allows(&self, sender: Option<&str>) -> bool {
        sender.is_some() && self.watch.owner(FRONTEND_NAME) == sender
    }

    /// Offers a bus message: the owner lookup reply or a `NameOwnerChanged` signal.
    pub fn handle(&mut self, bus: &mut Bus, message: &Message) -> io::Result<OwnerChange> {
        let change = self.watch.handle(bus.connection_mut(), message)?;

        match change {
            Some(change) if change.previous.is_some() => Ok(OwnerChange::Replaced),
            _ => Ok(OwnerChange::None),
        }
    }
}
