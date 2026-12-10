//! A refused TEST_ONLY request: which plane to blame, and its profiler instant.
use super::{Refused, Scanout};
use crate::render::planes::{Format, Slot};

impl Scanout {
    /// The plane to blame for a refused request: the lowest overlay first, then the
    /// primary plane; a game on the primary plane outranks windows on overlays.
    fn culprit(&self) -> Refused {
        let blamed = self
            .keys
            .iter()
            .flatten()
            .filter_map(|key| {
                let plane = self.planes.iter().find(|plane| plane.id == key.plane)?;
                Some((plane.slot, key.format))
            })
            .max_by_key(|(slot, _)| match slot {
                Slot::Overlay(index) => 2 + u16::from(*index),
                Slot::Primary => 1,
                Slot::Cursor => 0,
            });

        let (slot, format) = blamed.unwrap_or((Slot::Cursor, Format::linear(b"AR24")));

        Refused(slot, format)
    }
}

pub(super) fn profile_refusal(scanout: &Scanout, current: u64) -> Refused {
    let refusal = scanout.culprit();
    stilra_trace::profile::instant!(
        "kms-test-refused-plane",
        [
            current.wrapping_add(1),
            scanout
                .plane(refusal.0)
                .map_or(0, |plane| u64::from(plane.id)),
            u64::from(u32::from_le_bytes(refusal.1.fourcc)),
            refusal.1.modifier,
        ]
    );

    refusal
}
