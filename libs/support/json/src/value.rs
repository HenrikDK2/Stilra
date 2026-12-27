//! [`Value`] and [`Dict`]: the analyzer's data model, mirroring Python's dict/list/int/float.

use super::key::Key;

/// One JSON value. `Int` and `Float` stay distinct so output keeps Python's `1` versus `1.0`.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    /// Integers outside `i64` (kernel addresses, `u64::MAX` sentinels).
    Big(i128),
    Float(f64),
    Str(String),
    List(Vec<Value>),
    Dict(Dict),
}

pub static NULL: Value = Value::Null;

/// An insertion-ordered object. Lookup is linear: analyzer objects are small; build a `HashMap`
/// index locally where one is large.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dict {
    entries: Vec<(Key, Value)>,
}

impl Dict {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.entries
            .iter_mut()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Python `d[key] = value`: replace in place (keeping the position) or append.
    pub fn insert(&mut self, key: impl Into<Key>, value: impl Into<Value>) {
        let key = key.into();
        let value = value.into();

        match self.get_mut(&key) {
            Some(slot) => *slot = value,
            None => self.entries.push((key, value)),
        }
    }

    /// Drops spare capacity; parsed objects never grow again.
    pub fn shrink_to_fit(&mut self) {
        self.entries.shrink_to_fit();
    }

    /// Replace the value at entry `index`, keeping its key and position.
    pub fn set_at(&mut self, index: usize, value: Value) {
        self.entries[index].1 = value;
    }

    /// Append without the duplicate check; the caller guarantees `key` is new.
    pub fn push_unique(&mut self, key: Key, value: Value) {
        self.entries.push((key, value));
    }

    /// Python `d.setdefault(key, default)`.
    pub fn entry(&mut self, key: &str, default: impl FnOnce() -> Value) -> &mut Value {
        let index = match self.entries.iter().position(|(name, _)| name == key) {
            Some(index) => index,
            None => {
                self.entries.push((Key::from(key), default()));
                self.entries.len() - 1
            }
        };

        &mut self.entries[index].1
    }

    pub fn remove(&mut self, key: &str) -> Option<Value> {
        let index = self.entries.iter().position(|(name, _)| name == key)?;

        Some(self.entries.remove(index).1)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Key, &Value)> {
        self.entries.iter().map(|(key, value)| (key, value))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Key, &mut Value)> {
        self.entries.iter_mut().map(|(key, value)| (&*key, value))
    }

    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.entries.iter().map(|(key, _)| key)
    }

    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.entries.iter().map(|(_, value)| value)
    }

    /// Python `{**self, **other}`.
    pub fn extend<K: Into<Key>>(&mut self, other: impl IntoIterator<Item = (K, Value)>) {
        for (key, value) in other {
            self.insert(key, value);
        }
    }

    /// Stable sort of the entries, like `dict(sorted(d.items(), key=...))`.
    pub fn sort_by(
        &mut self,
        compare: impl FnMut(&(Key, Value), &(Key, Value)) -> std::cmp::Ordering,
    ) {
        self.entries.sort_by(compare);
    }
}

impl IntoIterator for Dict {
    type Item = (Key, Value);
    type IntoIter = std::vec::IntoIter<(Key, Value)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl<K: Into<Key>> FromIterator<(K, Value)> for Dict {
    fn from_iter<I: IntoIterator<Item = (K, Value)>>(items: I) -> Self {
        let mut dict = Dict::new();
        dict.extend(items);

        dict
    }
}

impl Value {
    /// Python `d.get(key)`: [`NULL`] for a missing key or a non-object.
    pub fn get(&self, key: &str) -> &Value {
        match self {
            Value::Dict(dict) => dict.get(key).unwrap_or(&NULL),
            _ => &NULL,
        }
    }

    /// Walk a dotted path: object keys and list indexes (`a.b.0.c`). [`NULL`] when any step is
    /// missing, so `value.path("a.b").as_f64()` reads a nested number in one call.
    pub fn path(&self, path: &str) -> &Value {
        path.split('.').fold(self, |node, step| match node {
            Value::Dict(dict) => dict.get(step).unwrap_or(&NULL),
            Value::List(items) => step
                .parse::<usize>()
                .ok()
                .and_then(|index| items.get(index))
                .unwrap_or(&NULL),
            _ => &NULL,
        })
    }

    pub fn has(&self, key: &str) -> bool {
        matches!(self, Value::Dict(dict) if dict.contains_key(key))
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// Python truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(flag) => *flag,
            Value::Int(number) => *number != 0,
            Value::Big(number) => *number != 0,
            Value::Float(number) => *number != 0.0,
            Value::Str(text) => !text.is_empty(),
            Value::List(items) => !items.is_empty(),
            Value::Dict(dict) => !dict.is_empty(),
        }
    }

    /// Python `isinstance(v, int)` (bool excluded, as the analyzer checks it).
    pub fn is_int(&self) -> bool {
        matches!(self, Value::Int(_) | Value::Big(_))
    }

    /// Python `isinstance(v, (int, float))` (bool excluded).
    pub fn is_number(&self) -> bool {
        matches!(self, Value::Int(_) | Value::Big(_) | Value::Float(_))
    }

    /// The number as `f64`; bools count as 0/1 like Python arithmetic.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(number) => Some(*number as f64),
            Value::Big(number) => Some(*number as f64),
            Value::Float(number) => Some(*number),
            Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
            _ => None,
        }
    }

    /// The number as `f64`, 0 when absent.
    pub fn f(&self) -> f64 {
        self.as_f64().unwrap_or(0.0)
    }

    /// An integer value (a float only when integral, like `int(x)` on whole floats).
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(number) => Some(*number),
            Value::Big(number) => i64::try_from(*number).ok(),
            Value::Bool(flag) => Some(i64::from(*flag)),
            Value::Float(number)
                if number.fract() == 0.0
                    && (i64::MIN as f64..-(i64::MIN as f64)).contains(number) =>
            {
                Some(*number as i64)
            }
            _ => None,
        }
    }

    /// The integer, 0 when absent.
    pub fn i(&self) -> i64 {
        self.as_i64().unwrap_or(0)
    }

    pub fn as_i128(&self) -> Option<i128> {
        match self {
            Value::Big(number) => Some(*number),
            Value::Float(number)
                if number.fract() == 0.0
                    && (i128::MIN as f64..-(i128::MIN as f64)).contains(number) =>
            {
                Some(*number as i128)
            }
            _ => self.as_i64().map(i128::from),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(text) => Some(text),
            _ => None,
        }
    }

    /// The string, empty when absent.
    pub fn s(&self) -> &str {
        self.as_str().unwrap_or("")
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(flag) => Some(*flag),
            _ => None,
        }
    }

    /// The list items, empty for a non-list.
    pub fn items(&self) -> &[Value] {
        match self {
            Value::List(items) => items,
            _ => &[],
        }
    }

    pub fn as_list_mut(&mut self) -> Option<&mut Vec<Value>> {
        match self {
            Value::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_dict(&self) -> Option<&Dict> {
        match self {
            Value::Dict(dict) => Some(dict),
            _ => None,
        }
    }

    pub fn as_dict_mut(&mut self) -> Option<&mut Dict> {
        match self {
            Value::Dict(dict) => Some(dict),
            _ => None,
        }
    }

    /// Object entries, empty for a non-object.
    pub fn entries(&self) -> impl Iterator<Item = (&Key, &Value)> {
        self.as_dict().into_iter().flat_map(Dict::iter)
    }

    /// Python `d[key] = value` on an object value; turns `Null` into an object first.
    pub fn set(&mut self, key: impl Into<Key>, value: impl Into<Value>) {
        if self.is_null() {
            *self = Value::Dict(Dict::new());
        }

        if let Value::Dict(dict) = self {
            dict.insert(key, value);
        }
    }

    /// Python `len()` of a list, object or string (characters).
    pub fn len(&self) -> usize {
        match self {
            Value::List(items) => items.len(),
            Value::Dict(dict) => dict.len(),
            Value::Str(text) => text.chars().count(),
            _ => 0,
        }
    }

    /// Whether `len()` is 0.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
