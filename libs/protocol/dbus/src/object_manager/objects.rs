use crate::Value;
use std::collections::BTreeMap;

/// Dictionary or array-of-entry entries with path or string keys.
pub(super) fn entries(value: Value) -> impl Iterator<Item = (String, Value)> {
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

/// Owned property tree, also usable for standalone property reads.
/// ```text
/// use stilra_dbus::{Value, object_manager::Objects};
/// let mut objects = Objects::default();
/// objects.replace("/adapter".into(), "org.example.Adapter".into(),
///     Value::dict_sv([("Powered".into(), Value::Bool(true))]));
/// assert_eq!(objects.get("/adapter", "org.example.Adapter").unwrap().flag("Powered"), Some(true));
/// ```
#[derive(Default)]
pub struct Objects(BTreeMap<String, BTreeMap<String, Properties>>);

/// Property names and unwrapped values for one interface.
/// ```text
/// use stilra_dbus::{Value, object_manager::Properties};
/// let mut properties = Properties::default();
/// properties.update(Value::dict_sv([("Powered".into(), Value::Bool(true))]));
/// assert_eq!(properties.flag("Powered"), Some(true));
/// ```
#[derive(Default)]
pub struct Properties(BTreeMap<String, Value>);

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

    pub(super) fn remove(&mut self, path: &str, interfaces: Value) {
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

    /// Replace the properties of one interface with a GetAll payload.
    pub fn replace(&mut self, path: String, interface: String, values: Value) {
        let mut properties = Properties::default();
        properties.update(values);
        self.0
            .entry(path)
            .or_default()
            .insert(interface, properties);
    }

    pub(super) fn existing(&mut self, path: &str, interface: &str) -> Option<&mut Properties> {
        self.0.get_mut(path)?.get_mut(interface)
    }
}

impl Properties {
    pub(super) fn invalidate(&mut self, names: &[Value]) {
        for name in names {
            if let Value::String(name) = name {
                self.0.remove(name);
            }
        }
    }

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

    pub fn wide_number(&self, key: &str) -> Option<u64> {
        match self.get(key)? {
            Value::U64(number) => Some(*number),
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
