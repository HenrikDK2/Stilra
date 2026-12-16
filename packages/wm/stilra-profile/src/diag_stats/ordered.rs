//! Insertion-ordered maps (Python dicts with non-string keys) and CPython set iteration order.

use std::collections::HashMap;
use std::hash::Hash;

/// A Python dict with hashable keys: insertion order plus a hash index.
#[derive(Clone, Debug)]
pub struct Ordered<K, V> {
    pub items: Vec<(K, V)>,
    index: HashMap<K, usize>,
}

impl<K, V> Default for Ordered<K, V> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<K: Hash + Eq + Clone, V> Ordered<K, V> {
    pub fn get(&self, key: &K) -> Option<&V> {
        self.index.get(key).map(|&slot| &self.items[slot].1)
    }

    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        let slot = *self.index.get(key)?;

        Some(&mut self.items[slot].1)
    }

    /// Python `d.setdefault(key, default())` (also `defaultdict[key]`).
    pub fn entry(&mut self, key: K, default: impl FnOnce() -> V) -> &mut V {
        let slot = match self.index.get(&key) {
            Some(&slot) => slot,
            None => {
                self.index.insert(key.clone(), self.items.len());
                self.items.push((key, default()));
                self.items.len() - 1
            }
        };

        &mut self.items[slot].1
    }

    /// Python `d[key] = value`: keeps the position of an existing key.
    pub fn insert(&mut self, key: K, value: V) {
        match self.index.get(&key) {
            Some(&slot) => self.items[slot].1 = value,
            None => {
                self.index.insert(key.clone(), self.items.len());
                self.items.push((key, value));
            }
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.items.iter().map(|(key, value)| (key, value))
    }

    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.items.iter().map(|(key, _)| key)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.items.iter().map(|(_, value)| value)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

const MODULUS: i128 = (1 << 61) - 1;
const LINEAR_PROBES: usize = 9;

/// CPython `hash(int)`.
fn py_hash(number: i128) -> u64 {
    let magnitude = (number.abs() % MODULUS) as i64;
    let hash = if number < 0 { -magnitude } else { magnitude };

    (if hash == -1 { -2 } else { hash }) as u64
}

/// A CPython `set` of ints, enough to reproduce its iteration order.
struct PySet {
    table: Vec<Option<(i128, u64)>>,
    fill: usize,
}

impl PySet {
    fn new() -> Self {
        Self {
            table: vec![None; 8],
            fill: 0,
        }
    }

    fn mask(&self) -> usize {
        self.table.len() - 1
    }

    fn resize(&mut self, minused: usize) {
        let mut size = 8;

        while size <= minused {
            size <<= 1;
        }

        let old = std::mem::replace(&mut self.table, vec![None; size]);

        for (key, hash) in old.into_iter().flatten() {
            self.insert_clean(key, hash);
        }
    }

    fn insert_clean(&mut self, key: i128, hash: u64) {
        let mask = self.mask();
        let mut perturb = hash;
        let mut slot = hash as usize & mask;

        loop {
            let probes = if slot + LINEAR_PROBES <= mask {
                LINEAR_PROBES
            } else {
                0
            };

            for offset in 0..=probes {
                if self.table[slot + offset].is_none() {
                    self.table[slot + offset] = Some((key, hash));
                    return;
                }
            }

            perturb >>= 5;
            slot = (slot
                .wrapping_mul(5)
                .wrapping_add(1)
                .wrapping_add(perturb as usize))
                & mask;
        }
    }

    /// Fill a free slot, then grow like `set_add_entry` once two thirds full.
    fn store(&mut self, slot: usize, key: i128, hash: u64) {
        let mask = self.mask();
        self.table[slot] = Some((key, hash));
        self.fill += 1;

        if self.fill * 5 >= mask * 3 {
            let used = self.fill;
            self.resize(if used > 50_000 { used * 2 } else { used * 4 });
        }
    }

    fn add(&mut self, key: i128, hash: u64) {
        let mask = self.mask();
        let mut perturb = hash;
        let mut slot = hash as usize & mask;

        loop {
            let probes = if slot + LINEAR_PROBES <= mask {
                LINEAR_PROBES
            } else {
                0
            };

            for offset in 0..=probes {
                match self.table[slot + offset] {
                    None => return self.store(slot + offset, key, hash),
                    Some((other, _)) if other == key => return,
                    Some(_) => {}
                }
            }

            perturb >>= 5;
            slot = (slot
                .wrapping_mul(5)
                .wrapping_add(1)
                .wrapping_add(perturb as usize))
                & mask;
        }
    }

    /// `set(d)` for a dict `d` with these keys.
    fn from_dict(keys: &[i128]) -> Self {
        let mut set = Self::new();

        if keys.len() * 5 >= set.mask() * 3 {
            set.resize(keys.len() * 2);
        }

        for &key in keys {
            set.add(key, py_hash(key));
        }

        set
    }

    /// `set_merge(self, other)`.
    fn merge(&mut self, other: &PySet) {
        if other.fill == 0 {
            return;
        }

        if (self.fill + other.fill) * 5 >= self.mask() * 3 {
            self.resize((self.fill + other.fill) * 2);
        }

        if self.fill == 0 && self.table.len() == other.table.len() {
            self.table.clone_from(&other.table);
            self.fill = other.fill;
        } else if self.fill == 0 {
            self.fill = other.fill;

            for &(key, hash) in other.table.iter().flatten() {
                self.insert_clean(key, hash);
            }
        } else {
            for &(key, hash) in other.table.iter().flatten() {
                self.add(key, hash);
            }
        }
    }
}

/// Iteration order of Python `set(left) | set(right)` for dicts `left`, `right` with int keys in
/// this order.
pub fn union_order(left: &[i128], right: &[i128]) -> Vec<i128> {
    let first = PySet::from_dict(left);
    let second = PySet::from_dict(right);
    let mut result = PySet::new();
    result.merge(&first);
    result.merge(&second);

    result
        .table
        .into_iter()
        .flatten()
        .map(|(key, _)| key)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_order_matches_cpython() {
        // Orders printed by CPython 3.13 for `list(set(dict.fromkeys(a)) | set(dict.fromkeys(b)))`.
        assert_eq!(union_order(&[9, 1, 17], &[2]), vec![9, 2, 1, 17]);
        assert_eq!(
            union_order(
                &[5, 13, 21, 29, 37, 3, 11, 19, 27, 35, 43, 51, 0, 8, 16],
                &[7, 15, 23, 64, 128, 256, 1000, 99, 5]
            ),
            vec![
                0, 64, 128, 3, 256, 5, 7, 8, 11, 13, 15, 16, 19, 21, 23, 27, 29, 35, 99, 37, 1000,
                43, 51
            ]
        );
        assert_eq!(union_order(&[100, 3], &[]), vec![3, 100]);
        assert_eq!(union_order(&[], &[]), Vec::<i128>::new());
    }
}
