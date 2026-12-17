//! Posting lists keyed by term, built on one thread per shard of the key space.
//!
//! Deriving the postings is the serial part of an index load; each shard scans all facts but
//! keeps only its own keys, so lists keep the order of a serial build (files in order).

use super::ctx_parse::Fact;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

const SHARDS: usize = 4;

/// FNV-1a: term and identifier keys are short, and SipHash dominated the derive step.
#[derive(Default)]
pub struct Fnv(u64);

pub const BASIS: u64 = 0xcbf2_9ce4_8422_2325;

pub fn fold(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }

    hash
}

impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0 = fold(if self.0 == 0 { BASIS } else { self.0 }, bytes);
    }
}

type Map<V> = HashMap<String, V, BuildHasherDefault<Fnv>>;

fn shard_of(key: &str) -> usize {
    usize::try_from(fold(BASIS, key.as_bytes()) % SHARDS as u64).unwrap_or(0)
}

/// Append to a posting list, cloning the key only for its first entry.
fn push<T>(map: &mut Map<Vec<T>>, key: &str, value: T) {
    match map.get_mut(key) {
        Some(list) => list.push(value),
        None => {
            map.insert(key.to_string(), vec![value]);
        }
    }
}

pub struct Shards<V> {
    maps: Vec<Map<Vec<V>>>,
}

/// The lists of one shard.
fn fill<V, F>(shard: usize, facts: &[(String, Fact)], emit: &F) -> Map<Vec<V>>
where
    F: Fn(usize, &Fact, &mut dyn FnMut(&str, V)),
{
    let mut map = Map::default();
    let mut keep = |key: &str, value: V| {
        if shard_of(key) == shard {
            push(&mut map, key, value);
        }
    };

    for (fid, (_, fact)) in facts.iter().enumerate() {
        emit(fid, fact, &mut keep);
    }

    map
}

impl<V: Send> Shards<V> {
    /// Posting lists of every key `emit` yields for each file, in file order.
    pub fn build<F>(facts: &[(String, Fact)], emit: F) -> Self
    where
        F: Fn(usize, &Fact, &mut dyn FnMut(&str, V)) + Sync,
    {
        let emit = &emit;
        let maps = std::thread::scope(|scope| {
            #[expect(
                clippy::needless_collect,
                reason = "perf-ok: every thread starts before the first join"
            )]
            let handles: Vec<_> = (0..SHARDS)
                .map(|shard| scope.spawn(move || fill(shard, facts, emit)))
                .collect();

            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        });

        Shards { maps }
    }

    pub fn get(&self, key: &str) -> &[V] {
        self.maps[shard_of(key)].get(key).map_or(&[], Vec::as_slice)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Vec<V>)> {
        self.maps.iter().flat_map(HashMap::iter)
    }

    /// Distinct keys.
    pub fn len(&self) -> usize {
        self.maps.iter().map(HashMap::len).sum()
    }
}
