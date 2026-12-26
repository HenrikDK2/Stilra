//! Redacted copies never put excluded pixels into the client's shared buffer.
use super::{Source, run_redacted};
use crate::{
    overlay::{Covered, Overlay, Piece},
    target::Target,
};
use stilra_sys::shared_mapping::SharedMapping;
use wm_core_api::layout::Rect;
use wm_settings::config::ExcludeMode;

const PUBLIC: u8 = 0x11;
const HIDDEN: u8 = 0xBB;
const SECRET: u8 = 0xAA;
const UNDERLAY: u8 = 0x22;
const MASK: [u8; 4] = [0x33, 0x33, 0x33, 0xFF];

/// A `width` x `height` buffer the way a client maps it: shared, readable at any time.
fn buffer(width: usize, height: usize) -> (Target, SharedMapping) {
    let size = width * height * 4;
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len(size as u64).unwrap();
    let client = SharedMapping::read_only(&file, size).unwrap();
    let wm = SharedMapping::read_write(&file, size).unwrap();

    (Target::mapped(wm, width * 4), client)
}

fn read(client: &SharedMapping, size: usize) -> Vec<u8> {
    let mut bytes = vec![0; size];
    client.read(0, &mut bytes).unwrap();
    bytes
}

/// A frame `width` pixels wide: hidden content in `hidden`, covered content in `secret`.
fn frame(width: usize, height: usize, hidden: Rect, secret: Rect) -> Vec<u8> {
    let mut frame = vec![PUBLIC; width * height * 4];

    for (rect, byte) in [(hidden, HIDDEN), (secret, SECRET)] {
        for y in rect.y..rect.y + rect.h {
            let start = (y as usize * width + rect.x as usize) * 4;
            frame[start..start + rect.w as usize * 4].fill(byte);
        }
    }

    frame
}

#[test]
fn excluded_pixels_never_reach_the_buffer_even_when_the_overlay_fails() {
    // The frame is wider than the 8x4 buffer (row-by-row writes) and one row
    // taller; damage covers it all, so the bottom row only fits the overlay.
    let (width, height) = (9, 5);
    let hidden = Rect::new(0, 0, 2, 4);
    let secret = Rect::new(4, 0, 4, 4);
    let pixels = frame(width, height, hidden, secret);
    let underlay = vec![UNDERLAY; width * height * 4];
    let (target, client) = buffer(8, 4);
    let source = Source {
        frame: &pixels,
        stride: width * 4,
        pool: None,
        lease: None,
    };
    // The first restored piece lies outside the buffer: restoring it fails before
    // the hidden piece is restored or the secret masked, as a truncated buffer would.
    let restored = [
        Piece {
            id: 2,
            rect: Rect::new(0, 4, 8, 1),
        },
        Piece {
            id: 1,
            rect: hidden,
        },
    ];
    let covered = [Covered {
        rect: secret,
        mode: ExcludeMode::Mask,
    }];
    let overlay = Overlay {
        mask: MASK,
        restored: &restored,
        covered: &covered,
        underlay: &underlay,
        frame: &pixels,
        stride: width * 4,
    };

    let copied = run_redacted(&source, &[Rect::new(0, 0, 8, 5)], &overlay, &target, |_| {
        Ok(())
    });

    assert!(
        copied.is_err(),
        "the overlay must fail on the piece outside the buffer"
    );
    let bytes = read(&client, 8 * 4 * 4);
    assert!(
        !bytes.contains(&SECRET),
        "covered pixels reached the client buffer"
    );
    assert!(
        !bytes.contains(&HIDDEN),
        "hidden pixels reached the client buffer"
    );
    assert!(bytes.contains(&PUBLIC), "uncovered damage is still copied");
}

#[test]
fn redacted_copy_restores_masks_and_frosts_from_the_source() {
    let (width, height) = (8, 4);
    let hidden = Rect::new(0, 0, 2, 4);
    let secret = Rect::new(4, 0, 2, 4);
    let frosted = Rect::new(6, 0, 2, 4);
    let pixels = frame(width, height, hidden, secret);
    let underlay = vec![UNDERLAY; width * height * 4];
    let (target, client) = buffer(width, height);
    let source = Source {
        frame: &pixels,
        stride: width * 4,
        pool: None,
        lease: None,
    };
    let restored = [Piece {
        id: 1,
        rect: hidden,
    }];
    let covered = [
        Covered {
            rect: secret,
            mode: ExcludeMode::Mask,
        },
        Covered {
            rect: frosted,
            mode: ExcludeMode::Blur,
        },
    ];
    let overlay = Overlay {
        mask: MASK,
        restored: &restored,
        covered: &covered,
        underlay: &underlay,
        frame: &pixels,
        stride: width * 4,
    };

    run_redacted(&source, &[Rect::new(0, 0, 8, 4)], &overlay, &target, |_| {
        Ok(())
    })
    .unwrap();

    let bytes = read(&client, width * height * 4);
    let pixel = |x: usize, y: usize| &bytes[(y * width + x) * 4..(y * width + x) * 4 + 4];
    assert_eq!(
        pixel(0, 0),
        [UNDERLAY; 4],
        "hidden content shows its underlay"
    );
    assert_eq!(pixel(2, 0), [PUBLIC; 4], "uncovered pixels are copied");
    assert_eq!(pixel(4, 3), MASK, "masked content is filled");
    // Frost averages the source frame over the piece, never the buffer.
    assert_eq!(pixel(7, 3), [PUBLIC, PUBLIC, PUBLIC, 0xFF]);
}
