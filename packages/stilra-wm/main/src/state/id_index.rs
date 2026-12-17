//! Index into `surfaces` of each window id, for loops that look up many ids.

use super::Surface;
use std::collections::HashMap;

/// Position in `surfaces` of each surface id: built once so `n` lookups cost one pass and `n`
/// hash probes instead of `n` scans. Valid until `surfaces` is reordered, added to or removed from.
struct IdIndex(HashMap<u32, usize>);

impl IdIndex {
    fn build(surfaces: &[Surface]) -> Self {
        let mut index = HashMap::with_capacity(surfaces.len());

        for (i, surface) in surfaces.iter().enumerate() {
            // The first surface with an id wins, as a front-to-back scan would find it.
            index.entry(surface.id).or_insert(i);
        }

        Self(index)
    }

    fn get(&self, id: u32) -> Option<usize> {
        self.0.get(&id).copied()
    }
}

/// Id lookups over a fixed `surfaces`: the first scans, a second one builds the index, so one
/// lookup never pays for a build and `n` cost one pass.
#[derive(Default)]
pub(crate) struct IdLookups {
    index: Option<IdIndex>,
    scanned: bool,
}

impl IdLookups {
    /// Position of the first surface with `id`; `surfaces` must not change between calls.
    pub(crate) fn find(&mut self, surfaces: &[Surface], id: u32) -> Option<usize> {
        if !self.scanned {
            self.scanned = true;

            return surfaces.iter().position(|surface| surface.id == id);
        }

        self.index
            .get_or_insert_with(|| IdIndex::build(surfaces))
            .get(id)
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
