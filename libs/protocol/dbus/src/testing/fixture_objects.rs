use crate::{Kind, Message, Type, Value};
use std::{collections::BTreeMap, io};

const MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

type Properties = BTreeMap<String, Value>;
type Interfaces = BTreeMap<String, Properties>;

/// A scripted peer's objects, with snapshots and signals built from the same state.
///
/// ```
/// use stilra_dbus::{Value, testing::FixtureObjects};
/// let mut objects = FixtureObjects::new("/");
/// objects.insert("/adapter", "org.example.Adapter", [("Powered", Value::Bool(true))]);
/// let changed = objects.set("/adapter", "org.example.Adapter", "Powered", Value::Bool(false))?;
/// assert_eq!(changed.member.as_deref(), Some("PropertiesChanged"));
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct FixtureObjects {
    root: String,
    objects: BTreeMap<String, Interfaces>,
}

impl FixtureObjects {
    pub fn new(root: &str) -> Self {
        Self {
            root: root.into(),
            objects: BTreeMap::new(),
        }
    }

    /// Seed or replace one interface. Other interfaces at the same path are preserved.
    pub fn insert<'a>(
        &mut self,
        path: &str,
        interface: &str,
        properties: impl IntoIterator<Item = (&'a str, Value)>,
    ) -> &mut Self {
        self.objects.entry(path.into()).or_default().insert(
            interface.into(),
            properties
                .into_iter()
                .map(|(key, value)| (key.into(), value))
                .collect(),
        );

        self
    }

    pub fn snapshot(&self) -> Value {
        dictionary(
            "a{oa{sa{sv}}}",
            self.objects.iter().map(|(path, interfaces)| {
                (Value::Path(path.clone()), interface_values(interfaces))
            }),
        )
    }

    pub fn properties(&self, path: &str, interface: &str) -> Option<Value> {
        Some(property_values(self.objects.get(path)?.get(interface)?))
    }

    /// Insert one interface and emit its InterfacesAdded payload.
    pub fn add<'a>(
        &mut self,
        path: &str,
        interface: &str,
        properties: impl IntoIterator<Item = (&'a str, Value)>,
    ) -> Message {
        self.insert(path, interface, properties);

        Message::signal(
            &self.root,
            MANAGER,
            "InterfacesAdded",
            vec![
                Value::Path(path.into()),
                dictionary(
                    "a{sa{sv}}",
                    [(
                        Value::String(interface.into()),
                        self.properties(path, interface).unwrap(),
                    )],
                ),
            ],
        )
    }

    /// Remove one interface and emit its InterfacesRemoved payload.
    pub fn remove(&mut self, path: &str, interface: &str) -> Option<Message> {
        let interfaces = self.objects.get_mut(path)?;
        interfaces.remove(interface)?;

        if interfaces.is_empty() {
            self.objects.remove(path);
        }

        Some(Message::signal(
            &self.root,
            MANAGER,
            "InterfacesRemoved",
            vec![
                Value::Path(path.into()),
                Value::Array(Type::Basic('s'), vec![Value::String(interface.into())]),
            ],
        ))
    }

    pub fn set(
        &mut self,
        path: &str,
        interface: &str,
        key: &str,
        value: Value,
    ) -> io::Result<Message> {
        self.update(path, interface, [(key, value)])
    }

    /// Merge properties into an installed interface and emit its PropertiesChanged payload.
    pub fn update<'a>(
        &mut self,
        path: &str,
        interface: &str,
        changed: impl IntoIterator<Item = (&'a str, Value)>,
    ) -> io::Result<Message> {
        let properties = self
            .objects
            .get_mut(path)
            .and_then(|interfaces| interfaces.get_mut(interface))
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "fixture interface not installed")
            })?;
        let changed = Value::dict_sv(changed.into_iter().map(|(key, value)| {
            properties.insert(key.into(), value.clone());
            (key.into(), value)
        }));

        Ok(Message::signal(
            path,
            PROPERTIES,
            "PropertiesChanged",
            vec![
                Value::String(interface.into()),
                changed,
                Value::Array(Type::Basic('s'), vec![]),
            ],
        ))
    }

    /// Serve the standard ObjectManager and Properties reads for this fixture.
    pub fn reply(&self, call: &Message) -> Option<Message> {
        Some(call.reply(self.body(call)?))
    }

    pub fn body(&self, call: &Message) -> Option<Vec<Value>> {
        if self.is_snapshot_call(call) {
            return Some(vec![self.snapshot()]);
        }

        match (
            call.kind,
            call.interface.as_deref(),
            call.member.as_deref(),
            call.body.as_slice(),
        ) {
            (Kind::Call, Some(PROPERTIES), Some("GetAll"), [Value::String(interface)]) => {
                Some(vec![self.properties(call.path.as_deref()?, interface)?])
            }
            _ => None,
        }
    }

    pub(super) fn is_snapshot_call(&self, call: &Message) -> bool {
        call.kind == Kind::Call
            && call.path.as_deref() == Some(&self.root)
            && call.interface.as_deref() == Some(MANAGER)
            && call.member.as_deref() == Some("GetManagedObjects")
    }
}

/// Build a fixture dictionary with an explicit signature, including when empty.
pub fn dictionary(signature: &str, items: impl IntoIterator<Item = (Value, Value)>) -> Value {
    let Type::Array(entry) = Type::parse(signature).unwrap().remove(0) else {
        panic!("fixture dictionary requires an array signature");
    };

    Value::Array(
        *entry,
        items
            .into_iter()
            .map(|(key, value)| Value::Entry(Box::new(key), Box::new(value)))
            .collect(),
    )
}

fn interface_values(interfaces: &Interfaces) -> Value {
    dictionary(
        "a{sa{sv}}",
        interfaces.iter().map(|(interface, properties)| {
            (
                Value::String(interface.clone()),
                property_values(properties),
            )
        }),
    )
}

fn property_values(properties: &Properties) -> Value {
    Value::dict_sv(
        properties
            .iter()
            .map(|(key, value)| (key.clone(), value.clone())),
    )
}
