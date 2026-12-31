//! Caller check: impl.portal calls only from the frontend's unique name.
//!
//! The owner of `org.freedesktop.portal.Desktop` is followed with a `NameWatch`.
//! Unknown owner: deny all.
use std::io;
use stilra_dbus::{Message, NameWatch};
use wm_portal_core::bus::Bus;

pub const FRONTEND_NAME: &str = "org.freedesktop.portal.Desktop";
pub const SYSTEMD_NAME: &str = "org.freedesktop.systemd1";
pub const PERMISSION_STORE_NAME: &str = "org.freedesktop.impl.portal.PermissionStore";
pub const ACCESS_DENIED: &str = "org.freedesktop.DBus.Error.AccessDenied";

pub struct Frontend {
    watch: NameWatch,
    systemd: NameWatch,
    permissions: NameWatch,
}

/// What a bus message did to the frontend owner.
pub enum OwnerChange {
    None,
    /// The previous owner (if any) is gone; its sessions must end.
    Replaced,
}

impl Frontend {
    /// Subscribes to owner changes, then asks for the current owners.
    pub fn watch(bus: &mut Bus) -> io::Result<Self> {
        let watch = NameWatch::name(bus.connection_mut(), FRONTEND_NAME)?;
        let systemd = NameWatch::name(bus.connection_mut(), SYSTEMD_NAME)?;
        let permissions = NameWatch::name(bus.connection_mut(), PERMISSION_STORE_NAME)?;

        Ok(Self {
            watch,
            systemd,
            permissions,
        })
    }

    pub fn allows(&self, sender: Option<&str>) -> bool {
        sender.is_some() && self.watch.owner(FRONTEND_NAME) == sender
    }

    pub fn systemd_owner(&self) -> Option<&str> {
        self.systemd.owner(SYSTEMD_NAME)
    }

    pub fn permissions_owner(&self) -> Option<&str> {
        self.permissions.owner(PERMISSION_STORE_NAME)
    }

    /// Offers a bus message: the owner lookup reply or a `NameOwnerChanged` signal.
    pub fn handle(&mut self, bus: &mut Bus, message: &Message) -> io::Result<OwnerChange> {
        let _ = self.systemd.handle(bus.connection_mut(), message)?;
        let _ = self.permissions.handle(bus.connection_mut(), message)?;
        let change = self.watch.handle(bus.connection_mut(), message)?;

        match change {
            Some(change) if change.previous.is_some() => Ok(OwnerChange::Replaced),
            _ => Ok(OwnerChange::None),
        }
    }
}
