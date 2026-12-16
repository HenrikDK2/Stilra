//! Lane storage: a heap `Vec`, or a named anonymous mapping that is released on demand.
use super::Sample;
use std::ops::{Deref, DerefMut};
use stilra_sys::anon_map::AnonMap;

#[derive(Default)]
pub(in crate::profile::recorder) struct Store {
    heap: Vec<Sample>,
    map: Option<AnonMap<Sample>>,
}

impl Store {
    /// Append into the mapping (created on first use for `cap` slots). `false` when the
    /// mapping is unavailable or full, so the caller falls back to the heap path.
    pub(super) fn push_mapped(&mut self, sample: Sample, cap: usize) -> bool {
        if self.map.is_none() && self.heap.is_empty() {
            self.map = AnonMap::new(cap, c"stilra:profile-lane");
        }

        self.map.as_mut().is_some_and(|map| map.push(sample))
    }

    pub(super) fn heap_mut(&mut self) -> &mut Vec<Sample> {
        &mut self.heap
    }

    /// Slots backing the lane so far: touched pages when mapped.
    pub(in crate::profile::recorder) fn resident_slots(&self) -> usize {
        match &self.map {
            Some(map) => map.resident_bytes() / size_of::<Sample>(),
            None => self.heap.capacity(),
        }
    }

    /// Move the samples out as a `Vec`, releasing the mapping at once.
    pub(in crate::profile::recorder) fn take_vec(&mut self) -> Vec<Sample> {
        match self.map.take() {
            Some(map) => map.as_slice().to_vec(),
            None => std::mem::take(&mut self.heap),
        }
    }
}

impl Deref for Store {
    type Target = [Sample];
    fn deref(&self) -> &[Sample] {
        match &self.map {
            Some(map) => map.as_slice(),
            None => &self.heap,
        }
    }
}

impl DerefMut for Store {
    fn deref_mut(&mut self) -> &mut [Sample] {
        match &mut self.map {
            Some(map) => map.as_mut_slice(),
            None => &mut self.heap,
        }
    }
}
