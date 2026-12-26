//! SPA dict encoding: Int `n_items`, then `n_items` key/value String pairs.
//!
//! Source: `push_dict` / `parse_dict` in
//! `src/modules/module-protocol-native/protocol-native.c`. Messages carry
//! a dict either inline in their own Struct or wrapped in a nested Struct
//! (`parse_dict_struct`); read the wrapped form with
//! `fields.next_struct()?.next_dict()`.

use super::MAX_DICT_ITEMS;
use super::builder::Builder;
use super::fields::Fields;
use crate::{Error, Result};

impl Builder<'_> {
    /// Writes `items` as inline dict fields of the open Struct.
    pub fn dict_fields<'s, I>(&mut self, items: I)
    where
        I: IntoIterator<Item = (&'s str, &'s str)>,
        I::IntoIter: ExactSizeIterator,
    {
        let items = items.into_iter();
        let Ok(count) = i32::try_from(items.len()) else {
            self.fail(Error::TooLarge);
            return;
        };

        self.int(count);

        for (key, value) in items {
            self.string(key);
            self.string(value);
        }
    }

    /// Writes `items` as a dict wrapped in its own Struct (`push_dict`).
    pub fn dict<'s, I>(&mut self, items: I)
    where
        I: IntoIterator<Item = (&'s str, &'s str)>,
        I::IntoIter: ExactSizeIterator,
    {
        let frame = self.push_struct();
        self.dict_fields(items);
        self.pop(frame);
    }
}

impl<'a> Fields<'a> {
    /// Reads inline dict fields: Int count (at most [`MAX_DICT_ITEMS`],
    /// as libspa's `MAX_DICT`), then that many key/value Strings.
    /// Validates every pair up front; a None value (NULL) reads as "".
    pub fn next_dict(&mut self) -> Result<Dict<'a>> {
        let count = self.next_int()?;
        let count = usize::try_from(count).map_err(|_| Error::Malformed("negative dict size"))?;

        if count > MAX_DICT_ITEMS {
            return Err(Error::TooLarge);
        }

        let items = self.clone();

        for _ in 0..count {
            self.next_string()?;
            self.next_opt_string()?;
        }

        Ok(Dict { items, count })
    }
}

/// Validated dict items borrowed from a message.
#[derive(Clone, Debug)]
pub struct Dict<'a> {
    items: Fields<'a>,
    count: usize,
}

impl<'a> Dict<'a> {
    /// Number of items.
    pub fn len(&self) -> usize {
        self.count
    }

    /// True when the dict has no items.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Items as `(key, value)` in wire order.
    pub fn iter(&self) -> DictIter<'a> {
        DictIter {
            items: self.items.clone(),
            remaining: self.count,
        }
    }

    /// Value of the first item with `key`.
    pub fn get(&self, key: &str) -> Option<&'a str> {
        self.iter()
            .find(|&(item_key, _)| item_key == key)
            .map(|(_, value)| value)
    }
}

/// Iterator over [`Dict`] items.
#[derive(Clone, Debug)]
pub struct DictIter<'a> {
    items: Fields<'a>,
    remaining: usize,
}

impl<'a> Iterator for DictIter<'a> {
    type Item = (&'a str, &'a str);

    fn next(&mut self) -> Option<(&'a str, &'a str)> {
        self.remaining = self.remaining.checked_sub(1)?;

        let key = self.items.next_string().ok()?;
        let value = self.items.next_opt_string().ok()?;

        Some((key, value.unwrap_or_default()))
    }
}
