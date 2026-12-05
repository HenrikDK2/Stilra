//! Share buffer ring: wm-allocated sealed memfd slots of one `wm_share_pool_v1`.
//!
//! Allocated once at `buffer_pool` at the pool's maximum size, never per frame.
//! Pages commit on first write, so slots of a cropped stream cost only what is used.
//! DmaBuf pools wrap each slot memfd as a linear udmabuf: same pages, no extra copy.

use super::{damage::FrameDamage, target::Target};
use std::{
    fs::File,
    io,
    os::fd::{AsFd, OwnedFd},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use stilra_sys::{
    dmabuf::{self, Udmabuf},
    shared_mapping::SharedMapping,
};

use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

const PAGE_SIZE: usize = 4096;

/// Slots per pool the protocol allows.
pub(crate) const SLOT_RANGE: std::ops::RangeInclusive<u32> = 2..=8;

/// Set once `/dev/udmabuf` opened; a failed probe is retried on the next call.
static UDMABUF_OPENED: AtomicBool = AtomicBool::new(false);

/// Whether `/dev/udmabuf` opens, so pools can add dma-bufs.
pub(crate) fn udmabuf_usable() -> bool {
    if UDMABUF_OPENED.load(Ordering::Relaxed) {
        return true;
    }

    let usable = Udmabuf::open().is_ok();

    UDMABUF_OPENED.store(usable, Ordering::Relaxed);

    usable
}

/// One ring slot: its memfd, the copy target over it, and damage since its last write.
pub(crate) struct Slot {
    pub(crate) file: File,
    /// udmabuf over `file`, for DmaBuf pools; shared with the worker write,
    /// which brackets its CPU access with DMA_BUF_IOCTL_SYNC.
    pub(crate) dmabuf: Option<Arc<OwnedFd>>,
    pub(crate) target: Arc<Target>,
    pub(crate) damage: FrameDamage,
    /// Where the pointer sprite was last drawn into this slot (embedded cursor streams).
    pub(crate) cursor: Option<super::cursor::Drawn>,
    /// Arm order while a `capture` is pending; the oldest armed slot fills first.
    armed: Option<u64>,
}

impl Slot {
    /// A sync_file that signals once consumers stop reading the slot's
    /// dma-buf; `None` when it is writable now or has no dma-buf.
    ///
    /// A failed poll or export counts as writable: the memfd write itself
    /// cannot fault, and the worker's sync start waits for any fence left.
    pub(crate) fn busy(&self) -> Option<OwnedFd> {
        let fd = self.dmabuf.as_deref()?.as_fd();

        if dmabuf::writable(fd).unwrap_or(true) {
            return None;
        }

        dmabuf::export_sync_file(fd, dmabuf::Access::Write).ok()
    }
}

/// Every slot of one pool, all `width` x `height` packed RGB with one stride.
pub(crate) struct Ring {
    pub(crate) slots: Vec<Slot>,
    pub(crate) fourcc: u32,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) stride: usize,
    /// Bytes of each slot memfd: stride * height rounded up to the page size.
    pub(crate) size: usize,
    next_arm: u64,
    /// Damage arrived since the last slot was written. Other slots may still hold
    /// older damage the consumer already saw; it never triggers a fill alone.
    fresh: bool,
}

/// Why a `capture` request cannot arm a slot.
pub(crate) enum ArmError {
    BadSlot,
    AlreadyArmed,
}

impl Ring {
    /// Allocate `count` slots of `width` x `height`, each fully damaged; with
    /// `dmabuf`, each slot also gets a udmabuf over its memfd.
    pub(crate) fn allocate(
        count: u32,
        width: i32,
        height: i32,
        dmabuf: bool,
        fourcc: u32,
    ) -> io::Result<Self> {
        let stride = width as usize * BYTES_PER_PIXEL;
        let size = (stride * height as usize).next_multiple_of(PAGE_SIZE);
        let full = FrameDamage::full(Rect::new(0, 0, width, height));
        let mut slots = Vec::with_capacity(count as usize);
        let device = dmabuf.then(Udmabuf::open).transpose()?;

        for _ in 0..count {
            let file = stilra_sys::memory::anonymous_file()?;
            file.set_len(size as u64)?;
            stilra_sys::memory::seal_size(&file)?;
            let map = SharedMapping::read_write(&file, size)?;

            // udmabuf needs the shrink seal set above and page-sized ranges.
            let dmabuf = match &device {
                Some(device) => Some(Arc::new(device.create(file.as_fd(), 0, size as u64)?)),
                None => None,
            };

            slots.push(Slot {
                file,
                dmabuf,
                target: Arc::new(Target::mapped(map, stride)),
                damage: full,
                cursor: None,
                armed: None,
            });
        }

        Ok(Self {
            slots,
            fourcc,
            width,
            height,
            stride,
            size,
            next_arm: 0,
            fresh: true,
        })
    }

    pub(crate) fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// Add `rect` (slot pixels) to the damage of every slot.
    pub(crate) fn damage(&mut self, rect: Rect) {
        let rect = rect.clip(self.bounds());
        self.fresh |= rect.w > 0 && rect.h > 0;

        for slot in &mut self.slots {
            slot.damage.add(rect);
        }
    }

    /// Mark every slot fully damaged: new pool, retarget, state change, refresh.
    pub(crate) fn damage_all(&mut self) {
        self.damage(self.bounds());
    }

    pub(crate) fn arm(&mut self, index: u32) -> Result<(), ArmError> {
        let slot = self
            .slots
            .get_mut(index as usize)
            .ok_or(ArmError::BadSlot)?;

        if slot.armed.is_some() {
            return Err(ArmError::AlreadyArmed);
        }

        slot.armed = Some(self.next_arm);
        self.next_arm += 1;

        Ok(())
    }

    /// Whether damage arrived since the last write: only then does an armed slot fill.
    pub(crate) fn has_fresh_damage(&self) -> bool {
        self.fresh
    }

    /// The embedded pointer changed: an armed slot fills even without composed damage.
    pub(crate) fn cursor_changed(&mut self) {
        self.fresh = true;
    }

    /// The slot armed longest ago, if any capture is pending.
    ///
    /// A dma-buf slot a consumer still reads (GPU import with a pending fence)
    /// must wait for [`Slot::busy`]'s fence before it is written.
    pub(crate) fn oldest_armed(&self) -> Option<usize> {
        (0..self.slots.len())
            .filter(|index| self.slots[*index].armed.is_some())
            .min_by_key(|index| self.slots[*index].armed)
    }

    /// Take the damage a slot write is about to copy. Damage arriving during
    /// the write collects for the next one.
    pub(crate) fn begin_write(&mut self, index: usize) -> FrameDamage {
        self.fresh = false;

        std::mem::take(&mut self.slots[index].damage)
    }

    /// A write stopped early: its damage is pending again.
    pub(crate) fn restore(&mut self, index: usize, damage: &FrameDamage) {
        for rect in damage.rects() {
            self.slots[index].damage.add(*rect);
        }

        self.fresh = true;
    }

    /// Clear the pending capture of a slot whose write finished.
    pub(crate) fn written(&mut self, index: usize) {
        self.slots[index].armed = None;
    }

    /// Drop every pending capture; returns their slot indices, oldest first.
    pub(crate) fn disarm_all(&mut self) -> impl Iterator<Item = u32> + use<> {
        let mut armed: [Option<(u64, u32)>; 8] = [None; 8];

        for (index, slot) in self.slots.iter_mut().enumerate() {
            if let Some(order) = slot.armed.take() {
                armed[index] = Some((order, index as u32));
            }
        }

        armed.sort_unstable_by_key(|entry| entry.map_or(u64::MAX, |(order, _)| order));

        armed.into_iter().flatten().map(|(_, index)| index)
    }
}
