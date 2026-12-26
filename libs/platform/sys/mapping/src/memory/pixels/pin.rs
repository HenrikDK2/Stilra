use super::{Mapping, PixelMemory, page_size};
use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

impl PixelMemory {
    /// Keeps the pages mapped for a device that reads them after this storage is
    /// resized, replaced or dropped. Writes stay allowed and never wait for the pin;
    /// while a [`PixelRead`] of it lives they land in a private copy instead.
    /// A pinned storage cannot be resized in place.
    pub fn pin(&self) -> Option<PixelPin> {
        let map = self.map.clone()?;
        Some(PixelPin {
            pages: 0..map.len,
            map,
        })
    }

    /// Keep the mapping alive but let the device import just the pages
    /// covering a viewport. The returned offset is relative to the first
    /// imported page. Out-of-bounds and empty regions cannot be imported.
    pub fn pin_region(&self, region: Range<usize>) -> Option<(PixelPin, usize)> {
        let mut pin = self.pin()?;
        if region.is_empty() || region.end > pin.len() {
            return None;
        }
        if region != pin.pages {
            let page = page_size();
            let start = region.start - region.start % page;
            let end = region.end.next_multiple_of(page).min(pin.len());
            pin.pages = start..end;
        }
        let offset = region.start - pin.pages.start;
        Some((pin, offset))
    }
}

/// Pages that stay mapped while this pin lives, whatever happens to their owner.
///
/// ```text
/// use stilra_sys_mapping::memory::PixelMemory;
/// let pixels = PixelMemory::new(8192);
/// let pin = pixels.pin().unwrap();
/// assert!(!pin.is_orphaned());
/// drop(pixels);
/// assert!(pin.is_orphaned());
/// assert_eq!(pin.len(), 8192);
/// ```
///
/// A pinned storage keeps its pages for the device: writes still land, but a resize
/// is refused instead of moving them, and the pages outlive a replaced owner.
///
/// ```text
/// use stilra_sys_mapping::memory::PixelMemory;
/// let mut pixels = PixelMemory::new(4096);
/// let pin = pixels.pin().unwrap();
/// let address = pin.address();
/// pixels[0] = 7;
/// assert!(pixels.resize(8192).is_err());
/// assert_eq!(pixels.len(), 4096);
/// pixels = PixelMemory::new(4096);
/// assert_ne!(pixels.pin().unwrap().address(), address);
/// // SAFETY: the pin keeps the replaced owner's page mapped and initialized.
/// assert_eq!(unsafe { *(address as *const u8) }, 7);
/// ```
#[derive(Clone)]
pub struct PixelPin {
    map: Arc<Mapping>,
    pages: Range<usize>,
}

impl PixelPin {
    /// Page-aligned start address of the pinned pages.
    pub fn address(&self) -> usize {
        self.map.base + self.pages.start
    }

    /// Mapped length in bytes. Whole pages up to the next page boundary are mapped.
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// True for a zero-length mapping.
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// Both pins cover the same import span of the same mapping.
    pub fn same_pages(&self, other: &Self) -> bool {
        self.same_mapping(other) && self.pages == other.pages
    }

    /// Both pins keep the same backing allocation alive.
    pub fn same_mapping(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.map, &other.map)
    }

    /// The owner released the pages and no other pin remains but this one.
    pub fn is_orphaned(&self) -> bool {
        Arc::strong_count(&self.map) == 1
    }

    /// Mark a device transfer that reads these pages as in flight until the returned
    /// guard drops. Take it before recording the transfer, on the owner's thread, and
    /// drop it only once the device finished: until then every mutable access to the
    /// owner copies the pixels to fresh pages first, so no CPU write races the read.
    pub fn device_read(&self) -> PixelRead {
        self.map.device_reads.fetch_add(1, Ordering::AcqRel);

        PixelRead {
            reads: self.map.device_reads.clone(),
        }
    }
}

/// A device transfer of pinned pixels in flight; see [`PixelPin::device_read`].
///
/// ```text
/// use stilra_sys_mapping::memory::PixelMemory;
/// let mut pixels = PixelMemory::new(4096);
/// let pin = pixels.pin().unwrap();
/// let read = pin.device_read();
/// pixels[0] = 7; // copy-on-write: the device keeps reading the old page
/// assert_ne!(pixels.pin().unwrap().address(), pin.address());
/// drop(read);
/// ```
pub struct PixelRead {
    reads: Arc<AtomicUsize>,
}

impl Drop for PixelRead {
    fn drop(&mut self) {
        self.reads.fetch_sub(1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cropped_pins_cover_exactly_the_intersecting_pages() {
        let page = page_size();
        let size = 4 * page + 12;
        let mut pixels = PixelMemory::new(size);
        let full = pixels.pin().unwrap();
        assert_eq!(pixels.pin_region(0..size).unwrap().0.len(), size);
        assert!(pixels.pin_region(1..1).is_none());
        assert!(pixels.pin_region(0..size + 1).is_none());

        let (crop, offset) = pixels.pin_region(page + 4..3 * page).unwrap();
        assert_eq!(crop.address(), full.address() + page);
        assert_eq!(offset, 4);
        assert_eq!(crop.len(), 2 * page);
        assert!(crop.same_mapping(&full));
        assert!(!crop.same_pages(&full));
        assert!(crop.same_pages(&pixels.pin_region(page..3 * page - 4).unwrap().0));
        assert!(!crop.same_pages(&pixels.pin_region(page..3 * page + 4).unwrap().0));
        let (tail, offset) = pixels.pin_region(4 * page + 4..size).unwrap();
        assert_eq!(tail.len(), 12);
        assert_eq!(offset, 4);
        drop(full);
        drop(crop);
        assert!(pixels.resize(2 * page).is_err());
        drop(tail);
        pixels.resize(2 * page).unwrap();
    }
}
