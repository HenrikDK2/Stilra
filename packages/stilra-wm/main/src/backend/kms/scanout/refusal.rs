//! A refused TEST_ONLY request: which plane to blame, and its profiler instant.
use super::{Refused, Scanout};
use crate::render::planes::{Format, Slot};

impl Scanout {
    /// The plane to blame for a refused request: client overlays first, then client
    /// primary scanout, then the cursor plane, and composed GPU targets last so a
    /// client or cursor refusal never poisons GPU scanout targets.
    fn culprit(&self) -> Refused {
        let blamed = self
            .keys
            .iter()
            .flatten()
            .filter_map(|key| {
                let plane = self.planes.iter().find(|plane| plane.id == key.plane)?;
                Some((plane.slot, key.surface, key.format))
            })
            .max_by_key(|(slot, surface, _)| match slot {
                Slot::Overlay(index) => 3 + u16::from(*index),
                Slot::Primary if surface.is_some() => 2,
                Slot::Cursor => 1,
                Slot::Primary => 0,
            });

        let (slot, surface, format) =
            blamed.unwrap_or((Slot::Cursor, None, Format::linear(b"AR24")));

        Refused(slot, surface, format)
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
            u64::from(u32::from_le_bytes(refusal.2.fourcc)),
            refusal.2.modifier,
        ]
    );

    refusal
}

impl Scanout {
    pub(super) fn note_cursor_request(&mut self, cursor: Option<super::CursorImage>) {
        self.cursor_dropped = cursor.is_some_and(|cursor| {
            self.plane(Slot::Cursor).is_some_and(|plane| {
                !self.request.iter().any(|assignment| {
                    assignment.plane == plane.id
                        && assignment.prop == super::request::Prop::FbId
                        && assignment.value == u64::from(cursor.fb)
                })
            })
        });
    }
}

impl super::State {
    /// The built request detached a cursor that was offered to its plane.
    pub(crate) fn scanout_cursor_refused(&self) -> bool {
        self.direct
            .scanout
            .as_ref()
            .is_some_and(|scanout| scanout.cursor_dropped)
    }

    pub(crate) fn repair_scanout_leases(&mut self, client: bool) {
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

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::backend::kms::scanout::{Key, device, key_index};
    use crate::render::planes::PlaneModel;
    use wm_core::layout::Rect;

    #[stilra_unit::test]
    fn cursor_refusal_blames_cursor_before_composed_gpu_targets() {
        let model: PlaneModel = "default".parse().unwrap();
        let mut scanout = Scanout::new(device::fake_planes(&model), 7, &model);
        let primary = scanout.plane(Slot::Primary).unwrap();
        let cursor = scanout.plane(Slot::Cursor).unwrap();
        let rect = Rect::new(0, 0, 64, 64);

        // Primary has composed GpuTargets (surface == None) and cursor plane is active.
        scanout.keys[key_index(Slot::Primary)] = Some(Key {
            plane: primary.id,
            surface: None,
            format: Format::linear(b"XR24"),
            source: rect,
            destination: rect,
        });
        scanout.keys[key_index(Slot::Cursor)] = Some(Key {
            plane: cursor.id,
            surface: None,
            format: Format::linear(b"AR24"),
            source: rect,
            destination: rect,
        });

        let Refused(slot, surface, _) = scanout.culprit();
        assert_eq!(slot, Slot::Cursor);
        assert_eq!(surface, None);

        // Once cursor is removed, composed GpuTargets is blamed only when alone.
        scanout.keys[key_index(Slot::Cursor)] = None;
        let Refused(slot, surface, _) = scanout.culprit();
        assert_eq!(slot, Slot::Primary);
        assert_eq!(surface, None);
    }

    #[stilra_unit::test]
    fn client_overlay_and_primary_carry_their_surface_id() {
        let model: PlaneModel = "default".parse().unwrap();
        let mut scanout = Scanout::new(device::fake_planes(&model), 7, &model);
        let primary = scanout.plane(Slot::Primary).unwrap();
        let overlay = scanout.plane(Slot::Overlay(0)).unwrap();
        let rect = Rect::new(0, 0, 64, 64);

        scanout.keys[key_index(Slot::Primary)] = Some(Key {
            plane: primary.id,
            surface: Some(7),
            format: Format::linear(b"XR24"),
            source: rect,
            destination: rect,
        });
        scanout.keys[key_index(Slot::Overlay(0))] = Some(Key {
            plane: overlay.id,
            surface: Some(42),
            format: Format::linear(b"XR24"),
            source: rect,
            destination: rect,
        });

        let Refused(slot, surface, _) = scanout.culprit();
        assert_eq!(slot, Slot::Overlay(0));
        assert_eq!(surface, Some(42));

        scanout.keys[key_index(Slot::Overlay(0))] = None;
        let Refused(slot, surface, _) = scanout.culprit();
        assert_eq!(slot, Slot::Primary);
        assert_eq!(surface, Some(7));
    }
}
