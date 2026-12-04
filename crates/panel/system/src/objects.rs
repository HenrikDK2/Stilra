use shared_dbus::Value;
use std::collections::BTreeMap;

pub(crate) const MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
pub(crate) const PROPS: &str = "org.freedesktop.DBus.Properties";

/// Dictionary or array-of-entry entries with path or string keys.
pub(crate) fn entries(value: Value) -> impl Iterator<Item = (String, Value)> {
    let values = match value {
        Value::Array(_, values) => values,
        _ => Vec::new(),
    };

    values.into_iter().filter_map(|entry| {
        let Value::Entry(key, value) = entry else {
            return None;
        };

        let (Value::Path(key) | Value::String(key)) = *key else {
            return None;
        };

        Some((key, *value))
    })
}

/// Object path to interface name to properties, as ObjectManager reports.
#[derive(Default)]
pub(crate) struct Objects(BTreeMap<String, BTreeMap<String, Properties>>);

/// Property name to unwrapped value for one interface.
#[derive(Default)]
pub(crate) struct Properties(BTreeMap<String, Value>);

impl Objects {
    pub fn all(&self, interface: &str) -> impl Iterator<Item = (&str, &Properties)> {
        self.0
            .iter()
            .filter_map(move |(path, interfaces)| Some((path.as_str(), interfaces.get(interface)?)))
    }

    pub fn get(&self, path: &str, interface: &str) -> Option<&Properties> {
        self.0.get(path)?.get(interface)
    }

    pub fn added(&mut self, path: String, interfaces: Value) {
        let object = self.0.entry(path).or_default();

        for (interface, values) in entries(interfaces) {
            let mut properties = Properties::default();

            properties.update(values);
            object.insert(interface, properties);
        }
    }

    pub fn forget(&mut self, path: &str) {
        self.0.remove(path);
    }

    pub fn remove(&mut self, path: &str, interfaces: Value) {
        if let Some(object) = self.0.get_mut(path)
            && let Value::Array(_, interfaces) = interfaces
        {
            for interface in interfaces {
                if let Value::String(name) = interface {
                    object.remove(&name);
                }
            }

            if object.is_empty() {
                self.0.remove(path);
            }
        }
    }

    pub fn props(&mut self, path: String, interface: String) -> &mut Properties {
        self.0
            .entry(path)
            .or_default()
            .entry(interface)
            .or_default()
    }

    pub fn existing(&mut self, path: &str, interface: &str) -> Option<&mut Properties> {
        self.0.get_mut(path)?.get_mut(interface)
    }
}

impl Properties {
    pub fn update(&mut self, values: Value) {
        for (key, value) in entries(values) {
            if let Value::Variant(value) = value {
                if let Some(slot) = self.0.get_mut(&key) {
                    *slot = *value;
                } else {
                    self.0.insert(key, *value);
                }
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::String(text) | Value::Path(text) => Some(text),
            _ => None,
        }
    }

    pub fn flag(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            Value::Bool(flag) => Some(*flag),
            _ => None,
        }
    }

    pub fn number(&self, key: &str) -> Option<u32> {
        match self.get(key)? {
            Value::U32(number) => Some(*number),
            _ => None,
        }
    }

    pub fn paths(&self, key: &str) -> impl Iterator<Item = &str> {
        let values = match self.get(key) {
            Some(Value::Array(_, elements)) => elements.as_slice(),
            _ => &[],
        };

        values.iter().filter_map(|element| match element {
            Value::Path(path) => Some(path.as_str()),
            _ => None,
        })
    }
}
