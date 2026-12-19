use super::*;
use stilra_dbus::owner_changed_rule;

impl Tray {
    pub(super) fn lookup(
        &mut self,
        name: &str,
        path: &str,
        sender: Option<&str>,
    ) -> io::Result<()> {
        if self.registrations.len() + self.lookups.len() >= LIMIT
            || sender.is_some_and(|sender| self.held_by(sender) >= SENDER_LIMIT)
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

    /// Registered and pending items that `sender` announced.
    fn held_by(&self, sender: &str) -> usize {
        let registered = self
            .registrations
            .iter()
            .filter(|entry| entry.owner == sender);
        let pending = self
            .lookups
            .iter()
            .filter(|entry| entry.sender.as_deref() == Some(sender));

        registered.count() + pending.count()
    }

    pub(super) fn bus_event(&mut self, message: &Message) -> io::Result<bool> {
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

    pub(super) fn watched_item_names(&self) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        let mut names = Vec::new();

        for name in self
            .registrations
            .iter()
            .map(|entry| &entry.name)
            .chain(self.lookups.iter().map(|entry| &entry.name))
        {
            if seen.insert(name.as_str()) {
                names.push(name.clone());
            }
        }

        names
    }

    pub(super) fn release_item_names(&mut self, names: &[String]) -> io::Result<()> {
        for name in names {
            self.release_item_name(name)?;
        }

        Ok(())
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
