mod ownership;

use super::*;
use std::collections::HashSet;

const BUS: &str = "org.freedesktop.DBus";
const LIMIT: usize = 64;
/// Items one sender may hold, so a single peer cannot take every slot.
const SENDER_LIMIT: usize = 4;

#[cfg(test)]
mod tests;

impl Tray {
    pub(super) fn handle(&mut self, message: &Message) -> io::Result<bool> {
        if self.watcher_name.handle(message) == Some(Ownership::Acquired) {
            self.signal("StatusNotifierHostRegistered", Vec::new())?;
        }

        if let Some(change) = self.watcher_owner.handle(&mut self.bus, message)?
            && !self.watcher_name.owned()
        {
            let watched = self.watched_item_names();
            self.registrations.clear();
            self.lookups.clear();
            self.release_item_names(&watched)?;
            self.menu = None;
            self.snapshot = None;

            if let Some(owner) = change.owner {
                self.bus.send(WATCHER.call(
                    &owner,
                    "RegisterStatusNotifierHost",
                    vec![Value::String(self.host_name.clone())],
                ))?;
                self.request_snapshot(&owner)?;
            } else {
                self.watcher_name = own_name(&mut self.bus, NAME, DO_NOT_QUEUE)?;
            }

            return Ok(true);
        }

        if self.watcher_name.owned()
            && message.kind == Kind::Call
            && message.path.as_deref() == Some(PATH)
        {
            self.watcher_call(message)?;
            return Ok(false);
        }

        if let Some(pending) = &self.snapshot
            && Some(pending.serial) == message.reply_serial
            && message.is_reply_from(Some(&pending.owner))
        {
            let pending = self.snapshot.take().expect("matched request");
            if pending.dirty {
                self.request_snapshot(&pending.owner)?;
                return Ok(false);
            }
            return if message.kind == Kind::Return {
                self.receive_snapshot(message)
            } else {
                Ok(false)
            };
        }

        if !self.watcher_name.owned()
            && message.sender.as_deref() == self.watcher_owner.owner(NAME)
            && (WATCHER.signal(message, ITEM_REGISTERED).is_some()
                || WATCHER.signal(message, ITEM_UNREGISTERED).is_some())
            && let Some(owner) = &message.sender
        {
            self.request_snapshot(owner)?;
            return Ok(false);
        }

        if let Some(changed) = self.click_answered(message) {
            return Ok(changed);
        }

        let mut changed = self.item_event(message)?;

        if message.sender.as_deref() == Some(BUS) {
            return self.bus_event(message);
        }

        if let Some((_, menu)) = &mut self.menu {
            changed |= menu.handle(&mut self.bus, message)?;
        }

        Ok(changed)
    }

    /// Read an item again when it says it changed, and keep what it answers.
    /// Returns whether an item is different now.
    fn item_event(&mut self, message: &Message) -> io::Result<bool> {
        let mut changed = false;

        for entry in &mut self.registrations {
            if entry.pending.is_some()
                && entry.pending == message.reply_serial
                && message.is_reply_from(Some(&entry.owner))
            {
                entry.pending = None;

                if message.kind == Kind::Return
                    && let Some(item) = Item::decode(entry.handle, message)
                    && entry.item.as_ref() != Some(&item)
                {
                    if entry.item.as_ref().and_then(|old| old.menu.as_ref()) != item.menu.as_ref()
                        && self
                            .menu
                            .as_ref()
                            .is_some_and(|(id, _)| *id == entry.handle)
                    {
                        self.menu = None;
                    }

                    entry.item = Some(item);
                    changed = true;
                }

                if std::mem::take(&mut entry.dirty) {
                    entry.refresh(&mut self.bus)?;
                }
            } else if message.kind == Kind::Signal
                && message.sender.as_deref() == Some(&entry.owner)
                && message.path.as_deref() == Some(&entry.path)
                && item_changed(message)
            {
                entry.refresh(&mut self.bus)?;
            }
        }

        Ok(changed)
    }

    /// Whether `message`, if it answers the last primary click, refused it.
    fn click_answered(&mut self, message: &Message) -> Option<bool> {
        let click = self.activation.as_mut().filter(|click| {
            !click.refused
                && message.reply_serial == Some(click.serial)
                && message.is_reply_from(Some(&click.owner))
        })?;
        click.refused = message.kind == Kind::Error;

        if !click.refused {
            self.activation = None;
            return Some(false);
        }

        Some(true)
    }

    fn signal(&mut self, member: &str, body: Vec<Value>) -> io::Result<()> {
        self.bus.send(Message::signal(PATH, NAME, member, body))?;
        Ok(())
    }

    fn watcher_call(&mut self, call: &Message) -> io::Result<()> {
        let items = watcher::snapshot(self.registrations.iter().map(Registration::address));

        for reply in watcher::dispatch(call, items)? {
            self.bus.send(reply)?;
        }

        if call
            .interface
            .as_deref()
            .is_none_or(|interface| interface == NAME)
            && call.member.as_deref() == Some("RegisterStatusNotifierItem")
            && let (Some(sender), [Value::String(value)]) = (&call.sender, call.body.as_slice())
            && let Some((name, path)) = watcher::address(value, sender)
        {
            self.lookup(name, path, Some(sender))?;
        }

        Ok(())
    }

    fn request_snapshot(&mut self, owner: &str) -> io::Result<()> {
        if let Some(pending) = self.snapshot.as_mut().filter(|p| p.owner == owner) {
            pending.dirty = true;
            return Ok(());
        }
        self.snapshot = Some(RegistrationRequest {
            serial: self
                .bus
                .send(WATCHER.get(owner, "RegisteredStatusNotifierItems"))?,
            owner: owner.into(),
            dirty: false,
        });
        Ok(())
    }

    fn receive_snapshot(&mut self, message: &Message) -> io::Result<bool> {
        let [Value::Variant(items)] = message.body.as_slice() else {
            return Ok(false);
        };

        let Value::Array(_, items) = items.as_ref() else {
            return Ok(false);
        };

        let addresses: Vec<_> = items
            .iter()
            .filter_map(|value| match value {
                Value::String(value) => watcher::address(value, ""),
                _ => None,
            })
            .take(LIMIT)
            .collect();
        // Index only for membership. Lookup requests follow the bounded snapshot order.
        let present: HashSet<_> = addresses.iter().copied().collect();
        let previous = self.registrations.len();
        let watched = self.watched_item_names();
        self.registrations
            .retain(|entry| present.contains(&(entry.name.as_str(), entry.path.as_str())));
        self.lookups
            .retain(|entry| present.contains(&(entry.name.as_str(), entry.path.as_str())));
        self.release_item_names(&watched)?;

        for (name, path) in addresses {
            self.lookup(name, path, None)?;
        }

        self.drop_stale_menu();

        Ok(previous != self.registrations.len())
    }

    fn drop_stale_menu(&mut self) {
        if self
            .menu
            .as_ref()
            .is_some_and(|(id, _)| !self.registrations.iter().any(|entry| entry.handle == *id))
        {
            self.menu = None;
        }
    }
}

fn item_changed(message: &Message) -> bool {
    match (message.interface.as_deref(), message.member.as_deref()) {
        (
            Some(item::INTERFACE),
            Some(
                "NewIcon" | "NewOverlayIcon" | "NewAttentionIcon" | "NewStatus" | "NewToolTip"
                | "NewTitle",
            ),
        ) => true,
        (Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged")) => {
            let Some(Value::String(interface)) = message.body.first() else {
                return false;
            };

            interface == item::INTERFACE
        }
        _ => false,
    }
}
