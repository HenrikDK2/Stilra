//! State changes between a real worker write and its Wayland completion.

#[path = "pace_test_client.rs"]
mod client;
#[path = "pace_test_events.rs"]
mod events;

use client::{Harness, Opened, Source};
use stilra_test::{HANG_TIMEOUT, Watchdog};

const OLD: [u8; 4] = [0x11, 0x55, 0x99, 0xff];
const NEW: [u8; 4] = [0x99, 0x55, 0x11, 0xff];

#[derive(Clone, Copy, Debug)]
enum Change {
    Private,
    Pause,
}

impl Change {
    fn request(self, objects: &Opened, on: bool) {
        match self {
            Self::Private => objects.manager.set_private(u32::from(on)),
            Self::Pause => objects.session.pause(u32::from(on)),
        }
    }

    fn pixel(self) -> [u8; 4] {
        match self {
            Self::Private => [0x20, 0x20, 0x20, 0xff],
            Self::Pause => [0x40, 0x40, 0x40, 0xff],
        }
    }
}

fn masked_completion(change: Change) {
    for source in Source::ALL {
        let _watchdog = Watchdog::start("capture state transition", HANG_TIMEOUT);
        let mut harness = Harness::new();
        let objects = harness.open(source);
        harness.start_copy(OLD, 1);
        change.request(&objects, true);
        harness.pump();
        harness.finish_copy();
        harness.assert_suppressed();
        harness.start_copy(NEW, 2);
        harness.finish_copy();
        harness.assert_frame(change.pixel(), 2);
    }
}

#[stilra_unit::test]
fn private_discards_pending_pixels_for_every_source() {
    masked_completion(Change::Private);
}

#[stilra_unit::test]
fn pause_discards_pending_pixels_for_every_source() {
    masked_completion(Change::Pause);
}

#[stilra_unit::test]
fn rapid_private_and_pause_toggles_do_not_revive_pending_pixels() {
    for source in Source::ALL {
        for change in [Change::Private, Change::Pause] {
            let _watchdog = Watchdog::start("rapid capture state transition", HANG_TIMEOUT);
            let mut harness = Harness::new();
            let objects = harness.open(source);
            harness.start_copy(OLD, 1);
            change.request(&objects, true);
            change.request(&objects, false);
            harness.pump();
            harness.finish_copy();
            harness.assert_suppressed();
            harness.start_copy(NEW, 2);
            harness.finish_copy();
            harness.assert_frame(NEW, 2);
        }
    }
}

#[stilra_unit::test]
fn lock_discards_pending_pixels_and_delivers_black_for_every_source() {
    for source in Source::ALL {
        for already_private in [false, true] {
            let _watchdog = Watchdog::start("capture lock transition", HANG_TIMEOUT);
            let mut harness = Harness::new();
            let objects = harness.open(source);
            if already_private {
                objects.manager.set_private(1);
                harness.pump();
            }
            harness.start_copy(OLD, 1);
            let _lock = harness.lock();
            harness.finish_copy();
            harness.assert_suppressed();
            harness.start_copy(NEW, 2);
            harness.finish_copy();
            harness.assert_frame([0, 0, 0, 0xff], 2);
        }
    }
}

const PUBLIC: [u8; 4] = [0x10, 0x20, 0x30, 0xff];
const SECRET_A: [u8; 4] = [0x00, 0x00, 0xff, 0xff];
const SECRET_B: [u8; 4] = [0xff, 0x00, 0x00, 0xff];
const MASK: [u8; 4] = [0x44, 0x33, 0x22, 0xff];

const NON_WINDOW_SOURCES: [Source; 6] = [
    Source::Output,
    Source::Region,
    Source::Ultrawide,
    Source::Switchable,
    Source::Thumbnail,
    Source::Still,
];

fn paint_secret(frame: &mut [u8], w: usize, h: usize, secret: wm_core::layout::Rect) {
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as i32, y as i32);
            let inside = px >= secret.x
                && px < secret.x + secret.w
                && py >= secret.y
                && py < secret.y + secret.h;
            let pixel = if !inside {
                PUBLIC
            } else if (x + y) % 2 == 0 {
                SECRET_A
            } else {
                SECRET_B
            };
            let start = (y * w + x) * 4;
            frame[start..start + 4].copy_from_slice(&pixel);
        }
    }
}

#[stilra_unit::test]
fn covered_mask_redacts_overlapped_secret_for_every_non_window_source() {
    use wm_capture::overlay::Covered;
    use wm_core::{config::ExcludeMode, layout::Rect};

    let secret = Rect::new(2, 2, 4, 4);
    for source in NON_WINDOW_SOURCES {
        let _watchdog = Watchdog::start("covered mask stream", HANG_TIMEOUT);
        let mut harness = Harness::new();
        let _objects = harness.open(source);
        harness
            .state_mut()
            .capture
            .exclude
            .layout
            .covered
            .push(Covered {
                rect: secret,
                mode: ExcludeMode::Mask,
            });
        harness.start_copy_pixels(|frame, w, h| paint_secret(frame, w, h, secret), MASK, 1);
        harness.finish_copy();

        let pixels = harness.last_ready_pixels();
        for y in 0..events::SIDE {
            for x in 0..events::SIDE {
                let start = (y * events::SIDE + x) * 4;
                let got = &pixels[start..start + 4];
                let inside = (2..6).contains(&x) && (2..6).contains(&y);
                if inside {
                    assert_eq!(got, MASK, "leaked secret pixel at ({x},{y}) for {source:?}");
                } else {
                    assert_eq!(
                        got, PUBLIC,
                        "corrupted public pixel at ({x},{y}) for {source:?}"
                    );
                }
            }
        }
    }
}

#[stilra_unit::test]
fn covered_blur_frosts_overlapped_secret_for_every_non_window_source() {
    use wm_capture::overlay::Covered;
    use wm_core::{config::ExcludeMode, layout::Rect};

    let secret = Rect::new(2, 2, 4, 4);
    for source in NON_WINDOW_SOURCES {
        let _watchdog = Watchdog::start("covered blur stream", HANG_TIMEOUT);
        let mut harness = Harness::new();
        let _objects = harness.open(source);
        harness
            .state_mut()
            .capture
            .exclude
            .layout
            .covered
            .push(Covered {
                rect: secret,
                mode: ExcludeMode::Blur,
            });
        harness.start_copy_pixels(|frame, w, h| paint_secret(frame, w, h, secret), MASK, 1);
        harness.finish_copy();

        let pixels = harness.last_ready_pixels();
        let expected_frost = [0x7f, 0x00, 0x7f, 0xff];
        for y in 0..events::SIDE {
            for x in 0..events::SIDE {
                let start = (y * events::SIDE + x) * 4;
                let got = &pixels[start..start + 4];
                let inside = (2..6).contains(&x) && (2..6).contains(&y);
                if inside {
                    assert_ne!(
                        got, SECRET_A,
                        "raw secret leaked at ({x},{y}) for {source:?}"
                    );
                    assert_ne!(
                        got, SECRET_B,
                        "raw secret leaked at ({x},{y}) for {source:?}"
                    );
                    assert_eq!(
                        got, expected_frost,
                        "wrong frost mean at ({x},{y}) for {source:?}"
                    );
                } else {
                    assert_eq!(
                        got, PUBLIC,
                        "corrupted public pixel at ({x},{y}) for {source:?}"
                    );
                }
            }
        }
    }
}

#[stilra_unit::test]
fn covered_mask_on_scaled_stream_rounds_outward_without_boundary_leak() {
    use wm_capture::overlay::Covered;
    use wm_core::{config::ExcludeMode, layout::Rect};

    // 16x16 source downscaled 2x into 8x8 slot; 1x1 secret at (5,5) falls inside
    // slot pixel (2,2)'s 2x2 box-filter footprint and must be fully masked, never blended.
    let _watchdog = Watchdog::start("scaled covered mask", HANG_TIMEOUT);
    let mut harness = Harness::new();
    let _objects = harness.open_sized(Source::Output, 16, 16);
    let secret = Rect::new(5, 5, 1, 1);
    harness
        .state_mut()
        .capture
        .exclude
        .layout
        .covered
        .push(Covered {
            rect: secret,
            mode: ExcludeMode::Mask,
        });
    harness.start_copy_pixels(|frame, w, h| paint_secret(frame, w, h, secret), MASK, 1);
    harness.finish_copy();

    let pixels = harness.last_ready_pixels();
    let at = |x: usize, y: usize| {
        let start = (y * events::SIDE + x) * 4;
        [
            pixels[start],
            pixels[start + 1],
            pixels[start + 2],
            pixels[start + 3],
        ]
    };
    assert_eq!(
        at(2, 2),
        MASK,
        "1x1 covered secret must mask its full scaled slot pixel"
    );
    assert_eq!(at(0, 0), PUBLIC);
    assert_eq!(at(7, 7), PUBLIC);
}

#[stilra_unit::test]
fn partial_damage_inside_covered_blur_expands_to_frost_block() {
    use crate::capture::{
        damage::FrameDamage,
        slot_covered::{SlotCovered, expand_damage},
    };
    use wm_core::{config::ExcludeMode, layout::Rect};

    let content = Rect::new(0, 0, 64, 64);
    let piece = SlotCovered {
        source: Rect::new(8, 8, 40, 40),
        slot: Rect::new(8, 8, 40, 40),
        mode: ExcludeMode::Blur,
    };
    // Tiny 2x2 damage inside block [16..32, 16..32] must expand to the whole 16x16 FROST_BLOCK.
    let mut damage = FrameDamage::default();
    damage.add(Rect::new(20, 20, 2, 2));
    expand_damage(&mut damage, content, content, &[piece]);

    let block = Rect::new(16, 16, 16, 16);
    assert!(
        damage.rects().iter().any(|r| r.clip(block) == block),
        "partial Blur damage must expand to full FROST_BLOCK, got {:?}",
        damage.rects()
    );
}

#[stilra_unit::test]
fn exclusion_layout_change_masks_inflight_non_window_copy() {
    use wm_core::config::{ExcludeMatch, ExcludeMode, ExcludeRule};

    let _watchdog = Watchdog::start("exclude inflight suppression", HANG_TIMEOUT);
    let mut harness = Harness::new();
    let _objects = harness.open(Source::Output);
    harness.start_copy(OLD, 1);

    // A secret surface is now excluded before the in-flight worker copy completes.
    let state = harness.state_mut();
    let mut scene = crate::testing::scene::Scene::new(1);
    let idx = scene.surface(0, 1);
    let mut surf = scene.state.surfaces.remove(idx);
    surf.mapped = true;
    surf.app_id = Some("secret".into());
    surf.rect = Some(wm_core::layout::Rect::new(0, 0, 8, 8));
    let id = surf.id;
    state.surfaces.push(surf);
    state.model.insert_with_geometry(id, None, None);
    state.capture.exclude.set_rules(vec![ExcludeRule {
        matcher: ExcludeMatch::AppId("secret".into()),
        mode: ExcludeMode::Mask,
        name: "secret".into(),
    }]);
    state.prepare_capture();

    harness.finish_copy();
    harness.assert_suppressed();
}
