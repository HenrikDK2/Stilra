//! Commit copies filled on another thread.
//!
//! `Canvas::commit_detach` takes a staging buffer out of the commit pool; the owning
//! thread keeps the [`DetachedRows`] and hands a worker its [`RowsTarget`]. While a
//! target lives, the buffer is neither reused nor freed: handing it back first frees
//! nothing and leaks the buffer instead, so a worker never writes freed memory.
use super::canvas::{Area, Canvas};
use super::commit_pool::{BUFFER_USAGE_TRANSFER_SRC, bucket};
use super::staging::Staging;
use crate::prelude::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// A staging buffer taken out of the pool for a copy that runs off this thread.
pub struct DetachedRows {
    staging: Option<Staging>,
    /// Shared with the live target; tells whether the current worker accessed the bytes.
    lent: Arc<AtomicBool>,
    len: usize,
    /// Pool lookup result before the worker initializes fresh rows.
    pooled: bool,
}

/// Where a worker writes a detached copy: the first `len` bytes of its mapping.
pub struct RowsTarget {
    address: *mut u8,
    len: usize,
    capacity: usize,
    written: Arc<AtomicBool>,
    pooled: bool,
}

// SAFETY: the address points into a mapping that its `DetachedRows` keeps alive and
// leaves untouched while this target exists (see the module comment); the target
// is the only writer.
unsafe impl Send for RowsTarget {}

impl DetachedRows {
    /// Bytes the copy writes.
    #[inline]
    pub fn bytes_len(&self) -> usize {
        self.len
    }

    /// The worker's destination; `None` while an earlier target is alive.
    pub fn target(&mut self) -> Option<RowsTarget> {
        let staging = self.staging.as_mut()?;
        Arc::get_mut(&mut self.lent)?;

        Some(RowsTarget {
            address: staging.address(),
            capacity: staging.len(),
            len: self.len,
            written: self.lent.clone(),
            pooled: self.pooled,
        })
    }

    /// The buffer and whether its bytes were initialized, once no target lives.
    fn reclaim(mut self) -> Option<(Staging, bool)> {
        let initialized = Arc::get_mut(&mut self.lent)?.load(Ordering::Relaxed);

        self.staging
            .take()
            .map(|staging| (staging, initialized || self.pooled))
    }
}

impl Drop for DetachedRows {
    #[inline]
    fn drop(&mut self) {
        if let Some(staging) = self.staging.take()
            && Arc::get_mut(&mut self.lent).is_none()
        {
            // A worker may still write it: never free or reuse it.
            std::mem::forget(staging);
        }
    }
}

impl RowsTarget {
    /// Bytes the copy writes.
    #[inline]
    pub fn bytes_len(&self) -> usize {
        self.len
    }

    /// The destination bytes, zeroed first when the buffer is new.
    pub fn bytes(&mut self) -> &mut [u8] {
        if !self.pooled && !self.written.load(Ordering::Relaxed) {
            // SAFETY: mapped for the full staging capacity, alive and exclusively ours
            // while this target exists (module comment).
            unsafe { self.address.write_bytes(0, self.capacity) };
        }

        self.written.store(true, Ordering::Relaxed);

        // SAFETY: as above, and initialized; the borrow of `self` keeps it unique.
        unsafe { std::slice::from_raw_parts_mut(self.address, self.len) }
    }
}

/// `Canvas` methods of this module.
pub trait CanvasCommitDetach {
    /// Takes a staging buffer of at least `len` bytes for texture `id`'s next commit,
    /// filled off this thread and handed back with `commit_attach` or
    /// `commit_return`. A new buffer is zeroed by its target, not here.
    fn commit_detach(&mut self, id: u32, len: usize) -> std::io::Result<DetachedRows>;

    /// Whether `rows` came from this canvas's device and no target writes it.
    fn commit_owns(&self, rows: &mut DetachedRows) -> bool;

    /// Queues the filled `rows` as the copy of `rect` into texture `id`, like
    /// `commit_reserve` followed by the copy. Hands `rows` back unless
    /// `commit_owns` holds, `id` exists, `rect` fits inside `id`, and `rows` is
    /// exactly `rect`'s size.
    fn commit_attach(
        &mut self,
        id: u32,
        rect: Area,
        rows: DetachedRows,
    ) -> Result<(), DetachedRows>;

    /// Takes back `rows` whose copy will not be uploaded; it stays pooled for
    /// texture `id` when it is this device's and initialized.
    fn commit_return(&mut self, id: u32, rows: DetachedRows);
}

impl CanvasCommitDetach for Canvas {
    fn commit_detach(&mut self, id: u32, len: usize) -> std::io::Result<DetachedRows> {
        let (staging, pooled) = match self.commits.take(id, len) {
            Some(staging) => (staging, true),
            None => {
                let graphics = self.graphics.clone();
                let staging = Staging::new(graphics, bucket(len), BUFFER_USAGE_TRANSFER_SRC)?;

                (staging, false)
            }
        };

        Ok(DetachedRows {
            staging: Some(staging),
            lent: Arc::new(AtomicBool::new(false)),
            len,
            pooled,
        })
    }

    #[inline]
    fn commit_owns(&self, rows: &mut DetachedRows) -> bool {
        Arc::get_mut(&mut rows.lent).is_some()
            && rows
                .staging
                .as_ref()
                .is_some_and(|staging| staging.same_device(&self.graphics))
    }

    fn commit_attach(
        &mut self,
        id: u32,
        rect: Area,
        mut rows: DetachedRows,
    ) -> Result<(), DetachedRows> {
        let Ok(size) = self.commit_rect_bytes(id, rect) else {
            return Err(rows);
        };

        let written = Arc::get_mut(&mut rows.lent).is_some_and(|written| *written.get_mut());

        if !written || !self.commit_owns(&mut rows) || rows.len != size {
            return Err(rows);
        }

        let pooled = rows.pooled;
        if let Some((staging, _)) = rows.reclaim() {
            self.commit_insert(id, rect, staging, pooled);
        }

        Ok(())
    }

    fn commit_return(&mut self, id: u32, mut rows: DetachedRows) {
        if !self.commit_owns(&mut rows) {
            return;
        }

        if let Some((staging, true)) = rows.reclaim() {
            self.commits.recycle_for(id, staging);
        }
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn detached_short_write_initializes_the_entire_bucket() {
    use crate::prelude::*;
    use crate::vk::{Canvas, Device, QuadPipelines};
    use std::rc::Rc;
    let Ok(device) = Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };

    // SAFETY: the canvas is private to this function or test.
    let mut canvas =
        unsafe { Canvas::new(Rc::new(QuadPipelines::new(Rc::new(device)).unwrap()), 8, 8) }
            .unwrap();
    let mut short = canvas.commit_detach(1, 4).unwrap();
    let mut target = short.target().unwrap();
    assert_eq!(target.capacity, bucket(4));
    target.bytes().fill(42);
    drop(target);
    canvas.commit_return(1, short);
    let mut large = canvas.commit_detach(1, 128).unwrap();
    assert!(large.pooled);

    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(1, 8, 4, true).unwrap();
    let area = Area {
        x: 0,
        y: 0,
        width: 8,
        height: 4,
    };
    large = canvas
        .commit_attach(1, area, large)
        .expect_err("pooled data must be filled again");
    let mut target = large.target().unwrap();
    assert_eq!(&target.bytes()[..4], &[42; 4]);
    assert_eq!(&target.bytes()[4..], &[0; 124]);
}
