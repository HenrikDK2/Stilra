use super::*;
use crate::scanout::{Key, Refused, Scanout, device, key_index};
use wm_core_api::layout::Rect;
use wm_kms_scanout::planes::PlaneModel;

#[test]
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

    let Refused(slot, surface, _) = culprit(&scanout);
    assert_eq!(slot, Slot::Cursor);
    assert_eq!(surface, None);

    // Once cursor is removed, composed GpuTargets is blamed only when alone.
    scanout.keys[key_index(Slot::Cursor)] = None;
    let Refused(slot, surface, _) = culprit(&scanout);
    assert_eq!(slot, Slot::Primary);
    assert_eq!(surface, None);
}

#[test]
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

    let Refused(slot, surface, _) = culprit(&scanout);
    assert_eq!(slot, Slot::Overlay(0));
    assert_eq!(surface, Some(42));

    scanout.keys[key_index(Slot::Overlay(0))] = None;
    let Refused(slot, surface, _) = culprit(&scanout);
    assert_eq!(slot, Slot::Primary);
    assert_eq!(surface, Some(7));
}
