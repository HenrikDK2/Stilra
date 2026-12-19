//! Validated shared-memory slot and crop bounds for [`super::Thumbnail`].

use stilra_sys::shared_mapping::SharedMapping;

pub(super) const MAX_WIDTH: u32 = 320;
pub(super) const MAX_HEIGHT: u32 = 200;
pub(super) const BPP: usize = 4;
/// Upper bound on one thumbnail memfd mapping (16x raw 320x200x4 = 256 KiB).
pub(super) const MAX_SLOT_BYTES: usize = 4 * 1024 * 1024;

pub(super) struct Slot {
    pub(super) memory: SharedMapping,
    pub(super) offset: usize,
    pub(super) stride: usize,
}

/// Validates a `SlotMemfd` announcement before mapping it.
pub(super) fn validate_slot(
    dims: (u32, u32),
    offset: u32,
    stride: u32,
    size: u32,
) -> Option<(usize, usize, usize)> {
    let size = usize::try_from(size).ok()?;
    if size == 0 || size > MAX_SLOT_BYTES {
        return None;
    }

    let offset = usize::try_from(offset).ok()?;
    let stride = usize::try_from(stride).ok()?;
    if offset >= size || stride == 0 {
        return None;
    }

    let width = usize::try_from(dims.0.min(MAX_WIDTH)).ok()?;
    let height = usize::try_from(dims.1.min(MAX_HEIGHT)).ok()?;
    if width > 0 && height > 0 {
        let row_bytes = width.checked_mul(BPP)?;
        if stride < row_bytes {
            return None;
        }
        let required = (height - 1)
            .checked_mul(stride)?
            .checked_add(row_bytes)?
            .checked_add(offset)?;
        if required > size {
            return None;
        }
    } else if stride < BPP || offset.checked_add(stride)? > size {
        return None;
    }

    Some((offset, stride, size))
}

/// Checks that a crop fits within the slot's stride and mapped byte length.
pub(super) fn crop_in_slot(slot: &Slot, (x, y): (u32, u32), (width, height): (u32, u32)) -> bool {
    if width == 0 {
        return false;
    }
    let Some(last_offset) = height.checked_sub(1) else {
        return false;
    };
    let Some(row_end) = (x as usize)
        .checked_add(width as usize)
        .and_then(|right| right.checked_mul(BPP))
    else {
        return false;
    };
    if row_end > slot.stride {
        return false;
    }

    let Some(end) = (y as usize)
        .checked_add(last_offset as usize)
        .and_then(|last_row| last_row.checked_mul(slot.stride))
        .and_then(|row_offset| slot.offset.checked_add(row_offset))
        .and_then(|row_offset| row_offset.checked_add(row_end))
    else {
        return false;
    };

    end <= slot.memory.len()
}

/// A crop inside the announced maximum that also fits the fixed thumbnail bounds;
/// a later Constraints event may announce a larger maximum than `MAX_WIDTH` / `MAX_HEIGHT`.
pub(super) fn crop_fits(
    maximum: (u32, u32),
    (x, y): (u32, u32),
    (width, height): (u32, u32),
) -> bool {
    width != 0
        && height != 0
        && width <= MAX_WIDTH
        && height <= MAX_HEIGHT
        && x.checked_add(width).is_some_and(|right| right <= maximum.0)
        && y.checked_add(height)
            .is_some_and(|bottom| bottom <= maximum.1)
}
