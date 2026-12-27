//! Lane storage: a heap `Vec`, or a named anonymous mapping that is released on demand.
use super::{
    super::packed::{Packed, names},
    Sample,
};
use std::ops::Range;
use std::sync::Mutex;
use stilra_sys_proc::anon_map::AnonMap;

enum Mapped {
    Wide(AnonMap<Sample>),
    Packed(AnonMap<Packed>),
}

#[derive(Default)]
pub(in crate::profile::recorder) struct Store {
    heap: Vec<Sample>,
    map: Option<Mapped>,
    first: usize,
}

enum View<'a> {
    Wide(&'a [Sample]),
    Packed(&'a [Packed]),
}

impl Store {
    /// Append into the mapping (created on first use for `cap` slots). `false` when the
    /// mapping is unavailable or full, so the caller falls back to the heap path.
    pub(super) fn push_mapped(&mut self, sample: Sample, cap: usize) -> bool {
        if self.map.is_none() && self.heap.is_empty() {
            // opt-switch: owner=lead since=2026-12-17
            self.map = if stilra_sys::opt!("profile-lane-packed") {
                stilra_sys::opt_active!("profile-lane-packed");
                AnonMap::new(cap, c"stilra:profile-lane").map(Mapped::Packed)
            } else {
                AnonMap::new(cap, c"stilra:profile-lane").map(Mapped::Wide)
            };
        }

        match &mut self.map {
            Some(Mapped::Wide(map)) => map.push(sample),
            Some(Mapped::Packed(map)) => map.push(Packed::new(sample)),
            None => false,
        }
    }

    pub(super) fn heap_mut(&mut self) -> &mut Vec<Sample> {
        &mut self.heap
    }

    fn view(&self) -> View<'_> {
        match &self.map {
            Some(Mapped::Wide(map)) => View::Wide(map.as_slice()),
            Some(Mapped::Packed(map)) => View::Packed(map.as_slice()),
            None => View::Wide(&self.heap),
        }
    }

    pub(super) fn len(&self) -> usize {
        match self.view() {
            View::Wide(slice) => slice.len(),
            View::Packed(slice) => slice.len(),
        }
    }

    /// Overwrite slot `index`, which must exist.
    pub(super) fn overwrite(&mut self, sample: Sample) {
        let index = self.first;
        self.first = (index + 1) % self.len();
        match &mut self.map {
            Some(Mapped::Wide(map)) => map.as_mut_slice()[index] = sample,
            Some(Mapped::Packed(map)) => map.as_mut_slice()[index] = Packed::new(sample),
            None => self.heap[index] = sample,
        }
    }

    /// Bytes one stored event takes.
    pub(in crate::profile::recorder) fn slot_bytes(&self) -> usize {
        match self.map {
            Some(Mapped::Packed(_)) => size_of::<Packed>(),
            None if self.heap.is_empty()
                // opt-switch: owner=lead since=2026-12-17
                && stilra_sys::opt!("profile-lane-mmap")
                // opt-switch: owner=lead since=2026-12-17
                && stilra_sys::opt!("profile-lane-packed") =>
            {
                size_of::<Packed>()
            }
            _ => size_of::<Sample>(),
        }
    }

    /// Bytes backing the lane so far: touched pages when mapped.
    pub(in crate::profile::recorder) fn resident_bytes(&self) -> usize {
        match &self.map {
            Some(Mapped::Wide(map)) => map.resident_bytes(),
            Some(Mapped::Packed(map)) => map.resident_bytes(),
            None => self.heap.capacity() * size_of::<Sample>(),
        }
    }

    /// Events whose timestamp passes `keep`.
    pub(in crate::profile::recorder) fn count_where(&self, keep: impl Fn(u64) -> bool) -> usize {
        match self.view() {
            View::Wide(slice) => slice.iter().filter(|s| keep(s.timestamp_ns)).count(),
            View::Packed(slice) => slice.iter().filter(|p| keep(p.timestamp_ns())).count(),
        }
    }

    /// Copy the events whose timestamp passes `keep` onto `out`, reserving exactly.
    pub(in crate::profile::recorder) fn append_where(
        &self,
        out: &mut Vec<Sample>,
        keep: impl Fn(u64) -> bool + Copy,
    ) {
        // Filtering has no exact size hint. Reserve before extending so even a small
        // worker tail cannot double a nearly full, large copy.
        if self.len() > out.capacity() - out.len() {
            out.reserve_exact(self.count_where(keep));
        }

        match self.view() {
            View::Wide(slice) => out.extend(
                slice[self.first..]
                    .iter()
                    .chain(&slice[..self.first])
                    .filter(|s| keep(s.timestamp_ns))
                    .copied(),
            ),
            View::Packed(slice) => {
                let names = names();
                out.extend(
                    slice[self.first..]
                        .iter()
                        .chain(&slice[..self.first])
                        .filter(|p| keep(p.timestamp_ns()))
                        .map(|p| p.sample(&names)),
                );
            }
        }
    }

    pub(in crate::profile::recorder) fn append_window(
        &self,
        out: &mut Vec<Sample>,
        window: &Range<u64>,
    ) {
        self.append_where(out, |at| window.contains(&at));
    }

    /// Move the samples out as a `Vec`, releasing the mapping at once.
    pub(in crate::profile::recorder) fn take_vec(&mut self) -> Vec<Sample> {
        let mut events = match self.map.take() {
            Some(Mapped::Wide(map)) => map.as_slice().to_vec(),
            Some(Mapped::Packed(map)) => {
                let names = names();
                map.as_slice().iter().map(|p| p.sample(&names)).collect()
            }
            None => std::mem::take(&mut self.heap),
        };

        events.rotate_left(std::mem::take(&mut self.first));
        events
    }
}

/// A store no longer written, shared with the dump worker. The lock is never contended:
/// every holder only reads.
pub(in crate::profile::recorder) struct Frozen(Mutex<Store>);

impl Frozen {
    pub(super) fn new(store: Store) -> Self {
        Self(Mutex::new(store))
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.0.lock().unwrap()
    }

    pub(in crate::profile::recorder) fn len(&self) -> usize {
        self.store().len()
    }

    pub(in crate::profile::recorder) fn count_where(&self, keep: impl Fn(u64) -> bool) -> usize {
        self.store().count_where(keep)
    }

    pub(in crate::profile::recorder) fn append_where(
        &self,
        out: &mut Vec<Sample>,
        keep: impl Fn(u64) -> bool + Copy,
    ) {
        self.store().append_where(out, keep);
    }

    pub(in crate::profile::recorder) fn append_window(
        &self,
        out: &mut Vec<Sample>,
        window: &Range<u64>,
    ) {
        self.store().append_window(out, window);
    }

    pub(in crate::profile::recorder) fn resident_bytes(&self) -> usize {
        self.store().resident_bytes()
    }

    pub(in crate::profile::recorder) fn occupied_bytes(&self) -> usize {
        let store = self.store();
        store.len() * store.slot_bytes()
    }
}
