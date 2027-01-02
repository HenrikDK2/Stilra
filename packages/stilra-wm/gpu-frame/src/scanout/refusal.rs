//! A refused TEST_ONLY request: which plane to blame, and its profiler instant.
use crate::plane_lease::PlaneLeaseState;
use crate::scanout::Refused;
use wm_kms_scanout::planes::Format;
use wm_kms_scanout::planes::Slot;
use wm_scanout_model::scanout::Scanout;

/// The plane to blame for a refused request: client overlays first, then client
/// primary scanout, then the cursor plane, and composed GPU targets last so a
/// client or cursor refusal never poisons GPU scanout targets.
pub fn culprit(scanout: &Scanout) -> Refused {
    let blamed = scanout
        .keys
        .iter()
        .flatten()
        .filter_map(|key| {
            let plane = scanout.planes.iter().find(|plane| plane.id == key.plane)?;
            Some((plane.slot, key.surface, key.format))
        })
        .max_by_key(|(slot, surface, _)| match slot {
            Slot::Overlay(index) => 3 + u16::from(*index),
            Slot::Primary if surface.is_some() => 2,
            Slot::Cursor => 1,
            Slot::Primary => 0,
        });

    let (slot, surface, format) = blamed.unwrap_or((Slot::Cursor, None, Format::linear(b"AR24")));

    Refused(slot, surface, format)
}

pub fn profile_refusal(scanout: &Scanout, current: u64) -> Refused {
    let refusal = culprit(scanout);
    stilra_trace::profile::instant!(
        "kms-test-refused-plane",
        [
            current.wrapping_add(1),
            scanout
                .plane(refusal.0)
                .map_or(0, |plane| u64::from(plane.id)),
            u64::from(u32::from_le_bytes(refusal.2.fourcc)),
            refusal.2.modifier,
        ]
    );

    refusal
}

/// Behaviour of [`State`] for this module.
pub trait ScanoutRefusalState: Sized {
    /// The built request detached a cursor that was offered to its plane.
    fn scanout_cursor_refused(&self) -> bool;

    fn repair_scanout_leases(&mut self, client: bool);
}

impl ScanoutRefusalState for super::State {
    /// The built request detached a cursor that was offered to its plane.
    fn scanout_cursor_refused(&self) -> bool {
        self.direct
            .scanout
            .as_ref()
            .is_some_and(|scanout| scanout.cursor_dropped)
    }

    fn repair_scanout_leases(&mut self, client: bool) {
        if self
            .direct
            .scanout
            .as_mut()
            .is_some_and(|scanout| std::mem::take(&mut scanout.repair_leases))
        {
            self.restore_refused_scanout_leases(client);
        }
    }
}

#[cfg(test)]
mod tests;
