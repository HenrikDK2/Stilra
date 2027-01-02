//! Storage of replaced diff results, so a warm changed-row diff does not allocate.

use crate::layout::Rect;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Default)]
pub struct Spare {
    table: Option<Arc<Vec<u64>>>,
    bands: Vec<Rect>,
}

/// The storage one row diff writes into.
pub struct Taken {
    table: Option<Arc<Vec<u64>>>,
    pub hashes: Vec<u64>,
    pub bands: Vec<Rect>,
}

impl Spare {
    #[inline]
    /// Keeps a row table nobody else holds.
    pub fn keep_table(&mut self, mut table: Arc<Vec<u64>>) {
        if Arc::get_mut(&mut table).is_some_and(|rows| rows.capacity() > 0) {
            self.table = Some(table);
        }
    }

    #[inline]
    /// Keeps the larger band list.
    pub fn keep_bands(&mut self, bands: Vec<Rect>) {
        if bands.capacity() > self.bands.capacity() {
            self.bands = bands;
        }
    }

    /// Keeps the storage another diff left unused.
    #[inline]
    pub fn merge(&mut self, other: Spare) {
        if let Some(table) = other.table {
            self.keep_table(table);
        }

        self.keep_bands(other.bands);
    }

    #[inline]
    #[must_use]
    /// Empty storage with room for `rows` hashes.
    pub fn take(&mut self, rows: usize) -> Taken {
        let mut table = self.table.take();
        let rows_of = table.as_mut().and_then(Arc::get_mut);
        let mut hashes = rows_of.map(std::mem::take).unwrap_or_default();
        hashes.clear();
        hashes.reserve(rows);

        let mut bands = std::mem::take(&mut self.bands);
        bands.clear();

        Taken {
            table,
            hashes,
            bands,
        }
    }
}

impl Taken {
    #[inline]
    #[must_use]
    /// The table of the hashes written, in the reused allocation when there is one.
    pub fn written(self) -> (Arc<Vec<u64>>, Vec<Rect>) {
        let hashes = match self.table {
            Some(mut table) => {
                *Arc::make_mut(&mut table) = self.hashes;
                table
            }
            None => Arc::new(self.hashes),
        };

        (hashes, self.bands)
    }

    #[inline]
    #[must_use]
    /// An aborted diff: an empty table and no bands.
    pub fn aborted(mut self, spare: &mut Spare) -> Arc<Vec<u64>> {
        self.hashes.clear();

        // An empty table without reused storage allocates no row buffer.
        let (hashes, bands) = if self.table.is_some() {
            self.written()
        } else {
            (Arc::default(), self.bands)
        };

        spare.keep_bands(bands);

        hashes
    }

    #[inline]
    #[must_use]
    /// No row changed and none was written: the storage stays spare.
    pub fn unused(self, spare: &mut Spare) -> Vec<Rect> {
        if let Some(mut table) = self.table {
            *Arc::make_mut(&mut table) = self.hashes;
            spare.keep_table(table);
        }

        self.bands
    }
}

/// Free job handles kept for reuse: beyond these, jobs allocate their own.
const HANDLES: usize = 16;

/// A job's state, shared with its worker, and its ticket's ready flag.
#[derive(Clone)]
pub struct Handles {
    pub state: Arc<AtomicU8>,
    pub ready: Rc<Cell<bool>>,
}

/// Handles of removed job records. The pool holds none for a job that has a record, so the
/// record's ready count still tells whether its commit is gone.
#[derive(Default)]
pub struct HandlePool(Vec<Handles>);

impl HandlePool {
    /// State `queued` and an unset ready flag, from a removed job when all have let go.
    #[inline]
    #[must_use]
    pub fn take(&mut self, queued: u8) -> Handles {
        // A ticket may outlive its record, and a superseded job's flag its successor's.
        let free = self.0.iter().position(|handles| {
            Arc::strong_count(&handles.state) == 1 && Rc::strong_count(&handles.ready) == 1
        });

        if let Some(at) = free {
            let handles = self.0.swap_remove(at);
            handles.state.store(queued, Ordering::Release);
            handles.ready.set(false);

            return handles;
        }

        Handles {
            state: Arc::new(AtomicU8::new(queued)),
            ready: Rc::new(Cell::new(false)),
        }
    }

    /// Takes the handles of a job record that was removed.
    #[inline]
    pub fn put(&mut self, handles: Handles) {
        if self.0.len() < HANDLES {
            self.0.push(handles);
        }
    }
}
