//! Insertion-ordered maps keyed by JSON values, with Python `dict` / `collections.Counter`
//! semantics (first-insertion order, stable `most_common`).

use crate::json::{Style, Value, write_into};
use std::collections::HashMap;

/// Hash key of a value used as a Python dict key or tuple: its compact JSON, with integral floats
/// written as integers (Python `1 == 1.0`).
pub fn key_of(value: &Value) -> String {
    let mut out = String::new();
    push_key(&mut out, value);

    out
}

fn push_key(out: &mut String, value: &Value) {
    match value {
        Value::Float(number) if number.fract() == 0.0 && number.abs() < 9.0e15 => {
            out.push_str(&(*number as i64).to_string());
        }
        Value::List(items) => {
            out.push('[');

            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }

                push_key(out, item);
            }

            out.push(']');
        }
        other => write_into(out, other, Style::Compact),
    }
}

/// Python `dict` keyed by JSON-shaped values, iterated in first-insertion order.
#[derive(Clone, Debug)]
pub struct Ordered<V> {
    index: HashMap<String, usize>,
    items: Vec<(Value, V)>,
}

impl<V> Default for Ordered<V> {
    fn default() -> Self {
        Self {
            index: HashMap::new(),
            items: Vec::new(),
        }
    }
}

impl<V> Ordered<V> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Python `d.setdefault(key, default())` (and `defaultdict` access).
    pub fn entry(&mut self, key: Value, default: impl FnOnce() -> V) -> &mut V {
        let name = key_of(&key);

        let slot = match self.index.get(&name) {
            Some(slot) => *slot,
            None => {
                self.items.push((key, default()));
                self.index.insert(name, self.items.len() - 1);
                self.items.len() - 1
            }
        };

        &mut self.items[slot].1
    }

    /// Python `d[key] = value`: replace in place or append.
    pub fn insert(&mut self, key: Value, value: V) {
        let name = key_of(&key);

        match self.index.get(&name) {
            Some(slot) => self.items[*slot].1 = value,
            None => {
                self.items.push((key, value));
                self.index.insert(name, self.items.len() - 1);
            }
        }
    }

    pub fn get(&self, key: &Value) -> Option<&V> {
        self.index
            .get(&key_of(key))
            .map(|slot| &self.items[*slot].1)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Value, &V)> {
        self.items.iter().map(|(key, value)| (key, value))
    }

    pub fn into_items(self) -> Vec<(Value, V)> {
        self.items
    }
}

/// Python `collections.Counter` of integer weights.
pub type Counter = Ordered<i128>;

impl Ordered<i128> {
    /// Python `counter[key] += weight`.
    pub fn add(&mut self, key: Value, weight: i128) {
        *self.entry(key, || 0) += weight;
    }

    /// Python `counter[key]` (0 when absent, without inserting).
    pub fn count(&self, key: &Value) -> i128 {
        self.get(key).copied().unwrap_or(0)
    }

    /// Python `counter.update(other)`.
    pub fn update(&mut self, other: &Counter) {
        for (key, weight) in other.iter() {
            self.add(key.clone(), *weight);
        }
    }

    /// Python `counter.most_common()`: by weight, descending, ties in insertion order.
    pub fn most_common(&self) -> Vec<(&Value, i128)> {
        let mut rows: Vec<(&Value, i128)> =
            self.iter().map(|(key, weight)| (key, *weight)).collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.1));

        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counter_keeps_python_order() {
        let mut counter = Counter::new();
        counter.add(Value::from("a"), 1);
        counter.add(Value::from("b"), 2);
        counter.add(Value::from("c"), 2);
        counter.add(Value::Float(1.0), 1);
        counter.add(Value::Int(1), 1);
        let order: Vec<String> = counter
            .most_common()
            .iter()
            .map(|(key, _)| key_of(key))
            .collect();
        assert_eq!(order, ["\"b\"", "\"c\"", "1", "\"a\""]);
        assert_eq!(counter.count(&Value::Int(1)), 2);
    }
}
