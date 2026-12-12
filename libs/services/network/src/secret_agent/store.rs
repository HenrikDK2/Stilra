mod replies;

use super::profile::{Secret, Secrets, dict_ss};
use std::{
    collections::VecDeque,
    io,
    os::fd::{AsFd, BorrowedFd},
};

use stilra_dbus::{Connection, Message, NameWatch, Type, Value};

const BUS: &str = "org.freedesktop.DBus";
const SERVICE: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const API: &str = "org.freedesktop.Secret.Service";
const ITEM: &str = "org.freedesktop.Secret.Item";
const COLLECTION: &str = "org.freedesktop.Secret.Collection";
const PROMPT: &str = "org.freedesktop.Secret.Prompt";
const DEFAULT: &str = "/org/freedesktop/secrets/aliases/default";
const UUID: &str = "connection-uuid";
const SETTING: &str = "setting-name";
const KEY: &str = "setting-key";

/// One Secret Service dh-ietf1024-sha256-aes128-cbc-pkcs7 session.
/// The host supplies its keyring implementation, with a fresh key per transaction.
pub trait Exchange {
    fn public_key(&self) -> &[u8];
    fn establish(&mut self, peer: &[u8]) -> io::Result<()>;
    fn encrypt(&self, plain: &[u8]) -> io::Result<([u8; 16], Vec<u8>)>;
    /// Decrypt in place and return the unpadded length. The caller erases
    /// the entire buffer, including on invalid padding or invalid text.
    fn decrypt(&self, iv: [u8; 16], bytes: &mut [u8]) -> io::Result<usize>;
}

pub type Factory = fn() -> io::Result<Box<dyn Exchange>>;

pub(super) enum Operation {
    Read { setting: String, interactive: bool },
    Save(VecDeque<(String, String, Secret)>),
    Delete,
}

enum Step {
    Find,
    Open,
    Search,
    Unlock,
    Prompt(String),
    Attributes(String),
    Read(String),
    Write,
    Delete,
    Done,
}

/// One transaction owns its bus connection and keyring session. Dropping it
/// discards late replies and releases service-side session resources.
pub(super) struct Store {
    bus: Connection,
    watch: NameWatch,
    operation: Operation,
    uuid: String,
    owner: Option<String>,
    activation: u32,
    pending: u32,
    step: Step,
    session: String,
    exchange: Option<Box<dyn Exchange>>,
    items: VecDeque<String>,
    values: Secrets,
}

impl Store {
    pub fn new(uuid: String, operation: Operation, factory: Factory) -> io::Result<Self> {
        let exchange = (!matches!(operation, Operation::Delete))
            .then(factory)
            .transpose()?;
        let mut bus = Connection::session()?;
        bus.protect_credentials();
        let watch = NameWatch::name(&mut bus, SERVICE)?;
        let activation = bus.send(Message::bus(
            "StartServiceByName",
            vec![Value::String(SERVICE.into()), Value::U32(0)],
        ))?;
        bus.add_match(
            "type='signal',interface='org.freedesktop.Secret.Prompt',member='Completed'",
        )?;

        Ok(Self {
            bus,
            watch,
            operation,
            uuid,
            owner: None,
            activation,
            pending: 0,
            step: Step::Find,
            session: String::new(),
            exchange,
            items: VecDeque::new(),
            values: Secrets::new(),
        })
    }

    pub fn wants_write(&self) -> bool {
        self.bus.wants_write()
    }

    pub fn ready(&mut self) -> io::Result<Option<Secrets>> {
        self.bus.flush()?;

        let mut replies = self.bus.poll_read_packed()?;
        let result = replies.iter().try_for_each(|reply| {
            if matches!(self.step, Step::Done) {
                Ok(())
            } else {
                self.dispatch(reply)
            }
        });
        replies.iter_mut().for_each(Message::erase_body);
        result?;
        Ok(matches!(self.step, Step::Done).then(|| std::mem::take(&mut self.values)))
    }

    fn search(&mut self) -> io::Result<()> {
        let setting = match &self.operation {
            Operation::Read { setting, .. } => Some(setting.as_str()),
            _ => None,
        };

        let attributes = dict_ss(
            [(UUID, Some(self.uuid.as_str())), (SETTING, setting)]
                .into_iter()
                .filter_map(|(name, value)| Some((name.into(), value?.into()))),
        );

        self.call(Step::Search, ROOT, API, "SearchItems", vec![attributes])
    }

    fn unlock(&mut self, paths: Vec<Value>) -> io::Result<()> {
        self.call(
            Step::Unlock,
            ROOT,
            API,
            "Unlock",
            vec![Value::Array(Type::Basic('o'), paths)],
        )
    }

    fn next(&mut self) -> io::Result<()> {
        match &mut self.operation {
            Operation::Read { .. } => {
                if let Some(path) = self.items.pop_front() {
                    return self.call(
                        Step::Attributes(path.clone()),
                        &path,
                        "org.freedesktop.DBus.Properties",
                        "Get",
                        vec![
                            Value::String(ITEM.into()),
                            Value::String("Attributes".into()),
                        ],
                    );
                }
            }
            Operation::Delete => {
                if let Some(path) = self.items.pop_front() {
                    return self.call(Step::Delete, &path, ITEM, "Delete", vec![]);
                }
            }
            Operation::Save(entries) => {
                if let Some((setting, key, secret)) = entries.pop_front() {
                    let properties = Value::dict_sv([
                        (
                            format!("{ITEM}.Label"),
                            Value::String(format!(
                                "Network secret for {}/{setting}/{key}",
                                self.uuid
                            )),
                        ),
                        (
                            format!("{ITEM}.Attributes"),
                            dict_ss([
                                (UUID.into(), self.uuid.clone()),
                                (SETTING.into(), setting),
                                (KEY.into(), key),
                                (
                                    "xdg:schema".into(),
                                    "org.freedesktop.NetworkManager.Connection".into(),
                                ),
                            ]),
                        ),
                    ]);
                    let (iv, encrypted) = self
                        .exchange
                        .as_ref()
                        .ok_or_else(unavailable)?
                        .encrypt(secret.as_bytes())?;
                    let secret = Value::Struct(vec![
                        Value::Path(self.session.clone()),
                        Value::Bytes(iv.to_vec()),
                        Value::Bytes(encrypted),
                        Value::String("text/plain".into()),
                    ]);
                    return self.call(
                        Step::Write,
                        DEFAULT,
                        COLLECTION,
                        "CreateItem",
                        vec![properties, secret, Value::Bool(true)],
                    );
                }
            }
        }

        self.step = Step::Done;

        Ok(())
    }

    fn call(
        &mut self,
        step: Step,
        path: &str,
        interface: &str,
        method: &str,
        args: Vec<Value>,
    ) -> io::Result<()> {
        self.pending = self.bus.send(Message::call(
            self.owner.as_deref().ok_or_else(unavailable)?,
            path,
            interface,
            method,
            args,
        ))?;
        self.step = step;

        Ok(())
    }
}

impl AsFd for Store {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.bus.as_fd()
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        if let (Step::Prompt(path), Some(owner)) = (&self.step, &self.owner) {
            let _ = self
                .bus
                .send(Message::call(owner, path, PROMPT, "Dismiss", vec![]));
        }
    }
}

fn paths(value: &Value) -> impl Iterator<Item = String> + '_ {
    let entries = match value {
        Value::Array(_, entries) => entries.as_slice(),
        _ => &[],
    };

    entries.iter().filter_map(|entry| match entry {
        Value::Path(path) if path != "/" => Some(path.clone()),
        _ => None,
    })
}

fn unavailable() -> io::Error {
    io::Error::other("Secret Service unavailable")
}
