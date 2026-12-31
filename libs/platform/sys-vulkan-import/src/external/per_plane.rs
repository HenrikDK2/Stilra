//! What a dma-buf copy keeps per plane, held inline so a copy allocates nothing.

use super::constants::MAX_MODIFIER_PLANES;
use std::io::{Error, Result};

/// Up to one item for each modifier memory plane, in push order.
pub(super) struct PerPlane<T>([Option<T>; MAX_MODIFIER_PLANES]);

impl<T> Default for PerPlane<T> {
    fn default() -> Self {
        Self([const { None }; MAX_MODIFIER_PLANES])
    }
}

impl<T> PerPlane<T> {
    pub(super) fn push(&mut self, item: T) -> Result<()> {
        let free = self.0.iter_mut().find(|slot| slot.is_none());
        *free.ok_or_else(|| Error::other("unsupported copy modifier or plane count"))? = Some(item);
        Ok(())
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &T> {
        self.0.iter().flatten()
    }

    pub(super) fn len(&self) -> usize {
        self.iter().count()
    }
}

impl<T> IntoIterator for PerPlane<T> {
    type Item = T;
    type IntoIter = std::iter::Flatten<std::array::IntoIter<Option<T>, MAX_MODIFIER_PLANES>>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter().flatten()
    }
}
