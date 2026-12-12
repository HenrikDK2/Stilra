use super::*;
use stilra_dbus::owner_changed_rule;

const BUS: &str = "org.freedesktop.DBus";
const LIMIT: usize = 64;

impl Tray {
    pub(super) fn handle(&mut self, message: &Message) -> io::Result<bool> {
        if self.watcher_name.handle(message) == Some(Ownership::Acquired) {
            self.signal("StatusNotifierHostRegistered", Vec::new())?;
        }

        if let Some(change) = self.watcher_owner.handle(&mut self.bus, message)?
            && !self.watcher_name.owned()
        {
            self.registrations.clear();
            self.lookups.clear();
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

        if self.snapshot.is_some()
            && self.snapshot == message.reply_serial
            && reply_from(message, self.watcher_owner.owner(NAME))
        {
            self.snapshot = None;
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

        let mut changed = false;

        for entry in &mut self.registrations {
            if entry.pending.is_some()
                && entry.pending == message.reply_serial
                && reply_from(message, Some(&entry.owner))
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

        if message.sender.as_deref() == Some(BUS) {
            return self.bus_event(message);
        }

        if let Some((_, menu)) = &mut self.menu {
            changed |= menu.handle(&mut self.bus, message)?;
        }

        Ok(changed)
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
        self.snapshot = Some(
            self.bus
                .send(WATCHER.get(owner, "RegisteredStatusNotifierItems"))?,
        );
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
        let previous = self.registrations.len();
        self.registrations
            .retain(|entry| addresses.contains(&(entry.name.as_str(), entry.path.as_str())));
        self.lookups
            .retain(|entry| addresses.contains(&(entry.name.as_str(), entry.path.as_str())));

        for (name, path) in addresses {
            self.lookup(name, path, None)?;
        }

        self.drop_stale_menu();

        Ok(previous != self.registrations.len())
    }

    fn lookup(&mut self, name: &str, path: &str, sender: Option<&str>) -> io::Result<()> {
        if self.registrations.len() + self.lookups.len() >= LIMIT
            || self
                .registrations
                .iter()
                .any(|entry| entry.name == name && entry.path == path)
            || self
                .lookups
                .iter()
                .any(|entry| entry.name == name && entry.path == path)
            || !valid_address(name, path)
        {
            return Ok(());
        }

        if !self.watching_item_name(name) {
            self.bus.add_match(&owner_changed_rule(name))?;
        }

        let serial = self.bus.send(Message::bus(
            "GetNameOwner",
            vec![Value::String(name.into())],
        ))?;
        self.lookups.push(Lookup {
            serial,
            name: name.into(),
            path: path.into(),
            sender: sender.map(str::to_owned),
        });

        Ok(())
    }

    fn bus_event(&mut self, message: &Message) -> io::Result<bool> {
        if let Some(index) = self
            .lookups
            .iter()
            .position(|entry| Some(entry.serial) == message.reply_serial)
        {
            let lookup = self.lookups.swap_remove(index);

            if let (Kind::Return, [Value::String(owner)]) = (message.kind, message.body.as_slice())
                && lookup.sender.as_ref().is_none_or(|sender| owner == sender)
            {
                self.next_id += 1;
                let mut entry = Registration {
                    handle: self.next_id,
                    name: lookup.name.clone(),
                    path: lookup.path,
                    owner: owner.clone(),
                    pending: None,
                    dirty: false,
                    item: None,
                };

                entry.refresh(&mut self.bus)?;

                if self.watcher_name.owned() {
                    self.signal(ITEM_REGISTERED, vec![Value::String(entry.address())])?;
                }

                self.registrations.push(entry);
            }

            self.release_item_name(&lookup.name)?;
            return Ok(false);
        }

        let [Value::String(name), Value::String(old), Value::String(new)] = message.body.as_slice()
        else {
            return Ok(false);
        };

        if message.kind != Kind::Signal
            || message.member.as_deref() != Some("NameOwnerChanged")
            || old.is_empty()
            || old == new
            || !self.watching_item_name(name)
        {
            return Ok(false);
        }

        self.lookups.retain(|lookup| lookup.name != *name);
        let mut changed = false;
        let mut index = 0;

        while let Some(entry) = self.registrations.get(index) {
            if entry.name != *name || entry.owner != *old {
                index += 1;
                continue;
            }

            let entry = self.registrations.remove(index);
            changed |= entry.item.is_some();

            if self.watcher_name.owned() {
                self.signal(ITEM_UNREGISTERED, vec![Value::String(entry.address())])?;
            }
        }

        self.drop_stale_menu();
        self.release_item_name(name)?;

        Ok(changed)
    }

    fn watching_item_name(&self, name: &str) -> bool {
        self.registrations.iter().any(|entry| entry.name == name)
            || self.lookups.iter().any(|entry| entry.name == name)
    }

    fn release_item_name(&mut self, name: &str) -> io::Result<()> {
        if !self.watching_item_name(name) {
            self.bus.send(Message::bus(
                "RemoveMatch",
                vec![Value::String(owner_changed_rule(name))],
            ))?;
        }

        Ok(())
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

fn reply_from(message: &Message, owner: Option<&str>) -> bool {
    matches!(message.kind, Kind::Return | Kind::Error)
        && (message.sender.as_deref() == owner && owner.is_some()
            || message.kind == Kind::Error && message.sender.as_deref() == Some(BUS))
}

fn valid_address(name: &str, path: &str) -> bool {
    name.len() <= 255
        && name.contains('.')
        && name
            .trim_start_matches(':')
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        && (path == "/"
            || path.strip_prefix('/').is_some_and(|path| {
                path.split('/').all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                })
            }))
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
