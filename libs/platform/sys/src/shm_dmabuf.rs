//! Client wl_shm buffers wrapped as dma-bufs, so a GPU samples the pool pages in place.
//!
//! `UDMABUF_CREATE` takes whole pages of a shrink-sealed memfd. A buffer that starts
//! inside a page is covered from the page boundary below it; the image then starts
//! `Range::offset` bytes into the dma-buf. The kernel is the judge of what qualifies
//! (shmem memfd, `F_SEAL_SHRINK` set, no write seal, at most `size_limit_mb`): any
//! refusal is an error here and the caller keeps copying that buffer.
//!
//! The dma-buf pins its pages until it is closed. Punching a hole in the pool leaves
//! the dma-buf on the old pages, so it shows stale pixels of the same client and
//! never another file's memory.
use crate::dmabuf::Udmabuf;
use std::io;
use std::os::fd::{BorrowedFd, OwnedFd};

mod pending;
pub use pending::Pending;

const PAGE: u64 = 4096;

/// A dma-buf over the pages that hold one wl_shm buffer.
pub struct Range {
    pub dmabuf: OwnedFd,
    /// Byte offset of the buffer's first pixel inside the dma-buf; under one page.
    pub offset: u32,
    /// Pinned bytes: whole pages.
    pub len: u64,
}

/// Pages `[start, start + len)` of the pool that hold `span` bytes at `offset`.
pub fn pages(offset: u64, span: u64) -> Option<(u64, u64)> {
    let start = offset / PAGE * PAGE;
    let end = offset.checked_add(span)?.checked_next_multiple_of(PAGE)?;

    (span > 0).then_some((start, end - start))
}

/// Wraps the `span` bytes at `offset` of `pool`. Fails for pools the kernel refuses.
pub fn wrap(device: &Udmabuf, pool: BorrowedFd<'_>, offset: u64, span: u64) -> io::Result<Range> {
    let (start, len) = pages(offset, span)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty or overflowing range"))?;
    let dmabuf = device.create(pool, start, len)?;

    Ok(Range {
        dmabuf,
        offset: (offset - start) as u32,
        len,
    })
}

/// Unswappable bytes one client may keep pinned through its wrapped buffers. A hole
/// punched in a pool leaves each dma-buf on its own old pages, so the bound counts
/// dma-buf bytes, not pool bytes.
pub const CLIENT_PIN_LIMIT: u64 = 256 << 20;

/// The kernel's `size_limit_mb` when its parameter cannot be read.
const DEFAULT_SIZE_LIMIT: u64 = 64 << 20;

/// Largest dma-buf the udmabuf driver creates, in bytes.
pub fn size_limit() -> u64 {
    std::fs::read_to_string("/sys/module/udmabuf/parameters/size_limit_mb")
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .map_or(DEFAULT_SIZE_LIMIT, |megabytes| {
            megabytes.saturating_mul(1 << 20)
        })
}

/// Where a 32-bit image lies in its pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub offset: u64,
    pub stride: u64,
    pub width: u32,
    pub height: u32,
}

impl Layout {
    /// Bytes from the first pixel through the last, or `None` for layouts a GPU
    /// copy cannot address: empty images, rows that overlap, and strides or offsets
    /// that are not whole pixels.
    pub fn span(&self) -> Option<u64> {
        let row = u64::from(self.width) * 4;

        if self.width == 0
            || self.height == 0
            || self.stride < row
            || !self.stride.is_multiple_of(4)
            || !self.offset.is_multiple_of(4)
        {
            return None;
        }

        self.stride
            .checked_mul(u64::from(self.height) - 1)?
            .checked_add(row)
            .filter(|span| self.offset.checked_add(*span).is_some())
    }
}

/// Span and pinned bytes of `layout`'s image, unless it cannot be copied or would
/// pin more than `limit` bytes. No system call: refusals cost nothing.
pub fn admit(layout: &Layout, limit: u64) -> io::Result<(u64, u64)> {
    let refuse = |reason| io::Error::new(io::ErrorKind::InvalidInput, reason);
    let span = layout
        .span()
        .ok_or_else(|| refuse("layout is not copyable"))?;
    let (_, len) = pages(layout.offset, span).ok_or_else(|| refuse("range overflows"))?;

    if len > limit {
        return Err(refuse("image exceeds the dma-buf size limit"));
    }

    Ok((span, len))
}

/// Wraps the image at `layout` of `pool` when [`admit`] allows it. The returned range
/// holds every byte of the image, so copies bounded by `Range::len` stay inside the
/// client's own pages. Never changes the pool's seals.
pub fn wrap_image(
    device: &Udmabuf,
    pool: BorrowedFd<'_>,
    layout: &Layout,
    limit: u64,
) -> io::Result<Range> {
    let (span, _) = admit(layout, limit)?;

    wrap(device, pool, layout.offset, span)
}

/// Pinned bytes per client, each capped at a limit.
pub struct Pins<K> {
    limit: u64,
    used: std::collections::HashMap<K, u64>,
}

impl<K: std::hash::Hash + Eq> Pins<K> {
    pub fn new(limit: u64) -> Self {
        Self {
            limit,
            used: std::collections::HashMap::new(),
        }
    }

    /// Whether `client` may pin `len` more bytes.
    pub fn allows(&self, client: &K, len: u64) -> bool {
        self.used(client)
            .checked_add(len)
            .is_some_and(|total| total <= self.limit)
    }

    /// Charges `len` bytes to `client`; false, charging nothing, past the limit.
    pub fn charge(&mut self, client: K, len: u64) -> bool {
        if !self.allows(&client, len) {
            return false;
        }

        *self.used.entry(client).or_default() += len;

        true
    }

    /// Returns `len` bytes charged to `client`.
    pub fn release(&mut self, client: &K, len: u64) {
        if let Some(used) = self.used.get_mut(client) {
            *used = used.saturating_sub(len);

            if *used == 0 {
                self.used.remove(client);
            }
        }
    }

    pub fn used(&self, client: &K) -> u64 {
        self.used.get(client).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod refusals;
#[cfg(test)]
mod tests;
