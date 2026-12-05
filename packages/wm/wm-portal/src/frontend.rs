//! Caller check: impl.portal calls only from the frontend's unique name.
//!
//! The owner of `org.freedesktop.portal.Desktop` is read with GetNameOwner at
//! startup and followed through NameOwnerChanged. Unknown owner: deny all.
use crate::bus::{Awaiting, Bus};
use std::io;
use stilra_dbus::{Kind, Message, Value};

pub const FRONTEND_NAME: &str = "org.freedesktop.portal.Desktop";
pub const ACCESS_DENIED: &str = "org.freedesktop.DBus.Error.AccessDenied";

/// Match rule for NameOwnerChanged signals about one bus name.
pub fn owner_changed_rule(name: &str) -> String {
    let sender = "sender='org.freedesktop.DBus'";

    format!("type='signal',{sender},member='NameOwnerChanged',arg0='{name}'")
}

#[derive(Default)]
pub struct Frontend {
    owner: Option<String>,
}

/// What a bus message did to the frontend owner.
pub enum OwnerChange {
    None,
    /// The previous owner (if any) is gone; its sessions must end.
    Replaced,
}

impl Frontend {
    /// Subscribes to owner changes, then asks for the current owner.
    pub fn watch(bus: &mut Bus) -> io::Result<()> {
        let rule = owner_changed_rule(FRONTEND_NAME);
        let add_match = Message::bus("AddMatch", vec![Value::String(rule)]);

        bus.call(add_match, Awaiting::Nothing)?;

        let lookup = Message::bus("GetNameOwner", vec![Value::String(FRONTEND_NAME.into())]);

        bus.call(lookup, Awaiting::FrontendOwner)
    }

    pub fn allows(&self, sender: Option<&str>) -> bool {
        self.owner.is_some() && self.owner.as_deref() == sender
    }

    /// GetNameOwner reply. An error means no owner yet.
    pub fn owner_reply(&mut self, reply: &Message) -> OwnerChange {
        let owner = match (reply.kind, reply.body.as_slice()) {
            (Kind::Return, [Value::String(owner)]) => Some(owner.clone()),
            _ => None,
        };

        self.set_owner(owner)
    }

    /// NameOwnerChanged(name, old, new) for the frontend name.
    pub fn owner_signal(&mut self, signal: &Message) -> OwnerChange {
        let from_bus = signal.sender.as_deref() == Some("org.freedesktop.DBus");
        let member = signal.member.as_deref() == Some("NameOwnerChanged");

        let [Value::String(name), _, Value::String(new_owner)] = signal.body.as_slice() else {
            return OwnerChange::None;
        };

        if !from_bus || !member || name != FRONTEND_NAME {
            return OwnerChange::None;
        }

        let owner = (!new_owner.is_empty()).then(|| new_owner.clone());

        self.set_owner(owner)
    }

    fn set_owner(&mut self, owner: Option<String>) -> OwnerChange {
        if owner == self.owner {
            return OwnerChange::None;
        }

        let had_owner = self.owner.is_some();

        self.owner = owner;

        if had_owner {
            OwnerChange::Replaced
        } else {
            OwnerChange::None
        }
    }
}
