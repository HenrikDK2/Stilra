use super::super::profile::strings;
use super::{
    API, BUS, DEFAULT, ITEM, KEY, Operation, PROMPT, ROOT, Step, Store, Value, paths, unavailable,
};

use std::io;
use stilra_dbus::{Kind, Message};

impl Store {
    pub(super) fn dispatch(&mut self, reply: &Message) -> io::Result<()> {
        if let Some(change) = self.watch.handle(&mut self.bus, reply)? {
            if self.owner.is_some() {
                return Err(unavailable());
            }

            self.owner = change.owner;

            if self.owner.is_some() {
                if matches!(self.operation, Operation::Delete) {
                    return self.search();
                }

                let public = self
                    .exchange
                    .as_ref()
                    .ok_or_else(unavailable)?
                    .public_key()
                    .to_vec();
                return self.call(
                    Step::Open,
                    ROOT,
                    API,
                    "OpenSession",
                    vec![
                        Value::String("dh-ietf1024-sha256-aes128-cbc-pkcs7".into()),
                        Value::Variant(Box::new(Value::Bytes(public))),
                    ],
                );
            }
        }

        let sender = reply.sender.as_deref();

        if sender == Some(BUS)
            && reply.kind == Kind::Error
            && (reply.reply_serial == Some(self.pending)
                || self.owner.is_none() && reply.reply_serial == Some(self.activation))
        {
            return Err(unavailable());
        }

        if self.owner.is_none() || sender != self.owner.as_deref() {
            return Ok(());
        }

        if let Step::Prompt(path) = &self.step
            && reply.kind == Kind::Signal
            && reply.path.as_ref() == Some(path)
            && reply.interface.as_deref() == Some(PROMPT)
            && reply.member.as_deref() == Some("Completed")
        {
            return match reply.body.as_slice() {
                [Value::Bool(false), Value::Variant(result)] => self.unlocked(result),
                _ => Err(unavailable()),
            };
        }

        if reply.reply_serial != Some(self.pending)
            || !matches!(reply.kind, Kind::Return | Kind::Error)
        {
            return Ok(());
        }

        if reply.kind == Kind::Error {
            return Err(unavailable());
        }

        self.operation_reply(&reply.body)
    }

    fn operation_reply(&mut self, body: &[Value]) -> io::Result<()> {
        match (&self.step, body) {
            (Step::Open, [Value::Variant(output), Value::Path(path)]) if path != "/" => {
                let Value::Bytes(public) = output.as_ref() else {
                    return Err(unavailable());
                };
                self.exchange
                    .as_mut()
                    .ok_or_else(unavailable)?
                    .establish(public)?;
                self.session.clone_from(path);

                if matches!(self.operation, Operation::Save(_)) {
                    self.unlock(vec![Value::Path(DEFAULT.into())])
                } else {
                    self.search()
                }
            }
            (Step::Search, [unlocked, Value::Array(_, locked)]) => {
                self.items.extend(paths(unlocked));

                if !locked.is_empty()
                    && matches!(
                        self.operation,
                        Operation::Read {
                            interactive: true,
                            ..
                        } | Operation::Delete
                    )
                {
                    self.unlock(locked.clone())
                } else {
                    self.next()
                }
            }
            (Step::Unlock, [unlocked, Value::Path(prompt)]) => {
                self.items.extend(paths(unlocked));

                if prompt == "/" {
                    self.next()
                } else {
                    self.call(
                        Step::Prompt(prompt.clone()),
                        prompt,
                        PROMPT,
                        "Prompt",
                        vec![Value::String(String::new())],
                    )
                }
            }
            (Step::Prompt(_), []) => Ok(()),
            (Step::Attributes(path), [Value::Variant(attrs)]) => {
                let key =
                    strings(attrs).and_then(|attrs| attrs.get(KEY).map(|key| (*key).to_owned()));

                match key {
                    Some(key) => self.call(
                        Step::Read(key),
                        &path.clone(),
                        ITEM,
                        "GetSecret",
                        vec![Value::Path(self.session.clone())],
                    ),
                    None => self.next(),
                }
            }
            (Step::Read(key), [Value::Struct(secret)]) => {
                let [
                    Value::Path(session),
                    Value::Bytes(iv),
                    Value::Bytes(sealed),
                    Value::String(_),
                ] = secret.as_slice()
                else {
                    return Err(unavailable());
                };
                if *session != self.session || sealed.is_empty() || !sealed.len().is_multiple_of(16)
                {
                    return Err(unavailable());
                }
                let iv = iv.as_slice().try_into().map_err(|_| unavailable())?;
                let exchange = self.exchange.as_ref().ok_or_else(unavailable)?;
                let mut bytes = sealed.clone();
                let result = exchange.decrypt(iv, &mut bytes).and_then(|length| {
                    let text = bytes
                        .get(..length)
                        .and_then(|plain| std::str::from_utf8(plain).ok())
                        .filter(|text| !text.contains('\0'))
                        .ok_or_else(unavailable)?;
                    Ok(super::Secret::from(text))
                });
                stilra_sys::secret::erase(&mut bytes);
                self.values.entry(key.clone()).or_insert(result?);
                self.next()
            }
            (Step::Write, [Value::Path(item), Value::Path(prompt)])
                if item != "/" && prompt == "/" =>
            {
                self.next()
            }

            (Step::Delete, [Value::Path(prompt)]) if prompt == "/" => self.next(),
            _ => Err(unavailable()),
        }
    }

    fn unlocked(&mut self, items: &Value) -> io::Result<()> {
        self.items.extend(paths(items));
        self.next()
    }
}
