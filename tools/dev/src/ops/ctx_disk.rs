//! Posting tables of the ctx snapshot: fixed-width value codecs and the open-addressing hash table
//! that is written whole and then read with positioned reads, one list per lookup.

use super::ctx_shards::{BASIS, fold};
use std::borrow::Cow;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::sync::Arc;

/// A posting value with a fixed-width encoding.
pub trait Codec: Sized + Clone {
    fn put(&self, out: &mut Vec<u8>);
    fn get(bytes: &mut &[u8]) -> Option<Self>;
}

pub fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (head, rest) = bytes.split_at_checked(count)?;
    *bytes = rest;

    Some(head)
}

pub fn word(bytes: &mut &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(take(bytes, 4)?.try_into().ok()?))
}

pub fn real(bytes: &mut &[u8]) -> Option<f32> {
    Some(f32::from_bits(word(bytes)?))
}

pub fn put_word(out: &mut Vec<u8>, value: usize) {
    out.extend(u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes());
}

impl Codec for usize {
    fn put(&self, out: &mut Vec<u8>) {
        put_word(out, *self);
    }

    fn get(bytes: &mut &[u8]) -> Option<Self> {
        Some(word(bytes)? as usize)
    }
}

impl Codec for (usize, f32) {
    fn put(&self, out: &mut Vec<u8>) {
        put_word(out, self.0);
        out.extend(self.1.to_bits().to_le_bytes());
    }

    fn get(bytes: &mut &[u8]) -> Option<Self> {
        Some((word(bytes)? as usize, real(bytes)?))
    }
}

impl Codec for (usize, usize, f32) {
    fn put(&self, out: &mut Vec<u8>) {
        put_word(out, self.0);
        put_word(out, self.1);
        out.extend(self.2.to_bits().to_le_bytes());
    }

    fn get(bytes: &mut &[u8]) -> Option<Self> {
        Some((word(bytes)? as usize, word(bytes)? as usize, real(bytes)?))
    }
}

/// A posting table read from the snapshot file on demand.
pub struct DiskMap {
    pub file: Arc<File>,
    pub table: u64,
    pub mask: u64,
    pub blob: u64,
    pub count: usize,
}

impl DiskMap {
    fn lookup<V: Codec>(&self, key: &str) -> Option<Vec<V>> {
        let hash = fold(BASIS, key.as_bytes());
        let mut slot = hash & self.mask;

        loop {
            let mut raw = [0_u8; 16];
            self.file
                .read_exact_at(&mut raw, self.table + slot * 16)
                .ok()?;
            let (stored, offset, length) = (
                u64::from_le_bytes(raw[..8].try_into().ok()?),
                u64::from(u32::from_le_bytes(raw[8..12].try_into().ok()?)),
                u32::from_le_bytes(raw[12..].try_into().ok()?) as usize,
            );

            if length == 0 {
                return None;
            }

            if stored == hash {
                let mut buffer = vec![0_u8; length];
                self.file
                    .read_exact_at(&mut buffer, self.blob + offset)
                    .ok()?;
                let mut bytes = buffer.as_slice();
                let size = word(&mut bytes)? as usize;
                let name = take(&mut bytes, size)?;

                if name == key.as_bytes() {
                    let count = word(&mut bytes)? as usize;

                    return (0..count).map(|_| V::get(&mut bytes)).collect();
                }
            }

            slot = (slot + 1) & self.mask;
        }
    }

    pub fn get<V: Codec>(&self, key: &str) -> Cow<'_, [V]> {
        Cow::Owned(self.lookup(key).unwrap_or_default())
    }
}

pub fn append(out: &mut Vec<u8>, bytes: &[u8]) -> u64 {
    let at = out.len() as u64;
    out.extend(bytes);

    at
}

/// Serialize `lists` as a hash table plus blob; returns (table, mask, blob, count).
pub fn write_map<'a, V: Codec + 'a>(
    out: &mut Vec<u8>,
    lists: impl Iterator<Item = (&'a String, &'a Vec<V>)>,
) -> [u64; 4] {
    let (mut blob, mut keys) = (Vec::new(), Vec::new());

    for (key, list) in lists {
        keys.push((fold(BASIS, key.as_bytes()), blob.len() as u64, 0_u32));
        put_word(&mut blob, key.len());
        blob.extend(key.as_bytes());
        put_word(&mut blob, list.len());
        list.iter().for_each(|value| value.put(&mut blob));
        let last = keys.len() - 1;
        keys[last].2 = u32::try_from(blob.len() as u64 - keys[last].1).unwrap_or(u32::MAX);
    }

    let slots = (keys.len() * 2).next_power_of_two().max(2);
    let mut table = vec![0_u8; slots * 16];

    for (hash, offset, length) in &keys {
        let mut slot = (*hash as usize) & (slots - 1);

        while table[slot * 16 + 12..slot * 16 + 16] != [0; 4] {
            slot = (slot + 1) & (slots - 1);
        }

        table[slot * 16..slot * 16 + 8].copy_from_slice(&hash.to_le_bytes());
        table[slot * 16 + 8..slot * 16 + 12].copy_from_slice(&(*offset as u32).to_le_bytes());
        table[slot * 16 + 12..slot * 16 + 16].copy_from_slice(&length.to_le_bytes());
    }

    let table_at = append(out, &table);
    let blob_at = append(out, &blob);

    [table_at, slots as u64 - 1, blob_at, keys.len() as u64]
}
