//! The order in which memory types are tried for an imported dma-buf.

/// `VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT`.
const DEVICE_LOCAL: u32 = 0x1;
/// `VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT`.
const HOST_VISIBLE: u32 = 0x2;

/// Indices of the types in `bits` (`flags` are the property flags per type) in the
/// order an imported system-memory dma-buf is tried: host-visible types that are not
/// device-local (GTT) first, other host-visible types next, device-local ones last.
/// Types of one rank keep their index order.
pub fn import_order(bits: u32, flags: &[u32]) -> Vec<u32> {
    let rank = |index: u32| {
        let flags = flags[index as usize];

        match (flags & HOST_VISIBLE != 0, flags & DEVICE_LOCAL != 0) {
            (true, false) => 0,
            (true, true) => 1,
            _ => 2,
        }
    };
    let mut order: Vec<u32> = (0..flags.len() as u32)
        .filter(|index| bits & (1 << index) != 0)
        .collect();

    // perf-ok: stable order matters (ties keep index order)
    order.sort_by_key(|index| rank(*index));

    order
}

#[cfg(test)]
mod tests {
    use super::*;

    const VRAM: u32 = DEVICE_LOCAL;
    const GTT: u32 = HOST_VISIBLE | 0x4;
    const BAR: u32 = DEVICE_LOCAL | HOST_VISIBLE;

    #[test]
    fn imported_fds_try_system_memory_before_vram() {
        // A RADV layout: VRAM, GTT, visible VRAM.
        let flags = [VRAM, GTT, BAR];

        assert_eq!(import_order(0b111, &flags), [1, 2, 0]);
        assert_eq!(import_order(0b101, &flags), [2, 0]);
        assert_eq!(import_order(0b001, &flags), [0]);
        assert!(import_order(0, &flags).is_empty());
    }

    #[test]
    fn types_of_one_rank_keep_index_order() {
        let flags = [GTT, VRAM, GTT, VRAM];

        assert_eq!(import_order(0b1111, &flags), [0, 2, 1, 3]);
    }
}
