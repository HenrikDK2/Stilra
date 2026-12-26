//! Commit copies filled on another thread.
//!
//! `Canvas::commit_detach` takes a staging buffer out of the commit pool; the owning
//! thread keeps the [`DetachedRows`] and hands a worker its [`RowsTarget`]. While a
//! target lives, the buffer is neither reused nor freed: handing it back first frees
//! nothing and leaks the buffer instead, so a worker never writes freed memory.
use super::canvas::{Area, Canvas};
use super::commit_pool::{BUFFER_USAGE_TRANSFER_SRC, bucket};
use super::staging::Staging;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// A staging buffer taken out of the pool for a copy that runs off this thread.
pub struct DetachedRows {
    staging: Option<Staging>,
    /// Shared with the live target; tells whether the bytes were initialized.
    lent: Arc<AtomicBool>,
    len: usize,
    /// Pool lookup result before the worker initializes fresh rows.
    pooled: bool,
}

/// Where a worker writes a detached copy: the first `len` bytes of its mapping.
pub struct RowsTarget {
    address: *mut u8,
    len: usize,
    initialized: Arc<AtomicBool>,
}

// SAFETY: the address points into a mapping that its `DetachedRows` keeps alive and
// leaves untouched while this target exists (see the module comment); the target
// is the only writer.
unsafe impl Send for RowsTarget {}

impl DetachedRows {
    /// Bytes the copy writes.
    pub fn bytes_len(&self) -> usize {
        self.len
    }

    /// The worker's destination; `None` while an earlier target is alive.
    pub fn target(&mut self) -> Option<RowsTarget> {
        let staging = self.staging.as_mut()?;
        Arc::get_mut(&mut self.lent)?;

        Some(RowsTarget {
            address: staging.address(),
            len: self.len,
            initialized: self.lent.clone(),
        })
    }

    /// The buffer and whether its bytes were initialized, once no target lives.
    fn reclaim(mut self) -> Option<(Staging, bool)> {
        let initialized = Arc::get_mut(&mut self.lent)?.load(Ordering::Relaxed);

        self.staging.take().map(|staging| (staging, initialized))
    }
}

impl Drop for DetachedRows {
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
    pub fn bytes_len(&self) -> usize {
        self.len
    }

    /// The destination bytes, zeroed first when the buffer is new.
    pub fn bytes(&mut self) -> &mut [u8] {
        if !self.initialized.load(Ordering::Relaxed) {
            // SAFETY: mapped for at least `len` bytes, alive and exclusively ours
            // while this target exists (module comment).
            unsafe { self.address.write_bytes(0, self.len) };
            self.initialized.store(true, Ordering::Relaxed);
        }

        // SAFETY: as above, and initialized; the borrow of `self` keeps it unique.
        unsafe { std::slice::from_raw_parts_mut(self.address, self.len) }
    }
}

impl Canvas {
    /// Takes a staging buffer of at least `len` bytes for texture `id`'s next commit,
    /// filled off this thread and handed back with `commit_attach` or
    /// `commit_return`. A new buffer is zeroed by its target, not here.
    pub fn commit_detach(&mut self, id: u32, len: usize) -> std::io::Result<DetachedRows> {
        let (staging, pooled) = match self.commits.take(id, len) {
            Some(staging) => (staging, true),
            None => {
                let graphics = self.target.graphics.clone();
                let staging = Staging::new(graphics, bucket(len), BUFFER_USAGE_TRANSFER_SRC)?;

                (staging, false)
            }
        };

        Ok(DetachedRows {
            staging: Some(staging),
            lent: Arc::new(AtomicBool::new(pooled)),
            len,
            pooled,
        })
    }

    /// Whether `rows` came from this canvas's device and no target writes it.
    pub fn commit_owns(&self, rows: &mut DetachedRows) -> bool {
        Arc::get_mut(&mut rows.lent).is_some()
            && rows
                .staging
                .as_ref()
                .is_some_and(|staging| staging.same_device(&self.target.graphics))
    }

    /// Queues the filled `rows` as the copy of `rect` into texture `id`, like
    /// `commit_reserve` followed by the copy. Hands `rows` back unless
    /// `commit_owns` holds, `id` exists, `rect` fits inside `id`, and `rows` is
    /// exactly `rect`'s size.
    pub fn commit_attach(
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

    /// Takes back `rows` whose copy will not be uploaded; it stays pooled for
    /// texture `id` when it is this device's and initialized.
    pub fn commit_return(&mut self, id: u32, mut rows: DetachedRows) {
        if !self.commit_owns(&mut rows) {
            return;
        }

        if let Some((staging, true)) = rows.reclaim() {
            self.commits.recycle_for(id, staging);
        }
    }
}

impl stilra_sys_vulkan_api::vk::CopyPool for Canvas {
    type Rows = DetachedRows;
    type Target = RowsTarget;

    fn commit_detach(&mut self, surface: u32, len: usize) -> std::io::Result<DetachedRows> {
        self.commit_detach(surface, len)
    }

    fn commit_return(&mut self, surface: u32, rows: DetachedRows) {
        self.commit_return(surface, rows);
    }

    fn reserved_bytes(rows: &DetachedRows) -> usize {
        rows.bytes_len()
    }

    fn target(rows: &mut DetachedRows) -> Option<RowsTarget> {
        rows.target()
    }

    fn target_len(target: &RowsTarget) -> usize {
        target.bytes_len()
    }

    fn target_bytes(target: &mut RowsTarget) -> &mut [u8] {
        target.bytes()
    }
}
