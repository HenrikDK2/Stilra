//! The window cards in grid order.
use super::{Rc, Toplevel};

/// The window cards in grid order; a view over the cached order, no copy.
pub struct Cards<'a> {
    pub(super) indices: Rc<[usize]>,
    pub(super) toplevels: &'a [Toplevel],
}

impl<'a> Cards<'a> {
    pub fn len(&self) -> usize {
        self.indices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&'a Toplevel> {
        self.indices.get(index).map(|&i| &self.toplevels[i])
    }

    pub fn iter(&self) -> impl Iterator<Item = &'a Toplevel> + '_ {
        let toplevels = self.toplevels;
        self.indices.iter().map(move |&i| &toplevels[i])
    }
}
