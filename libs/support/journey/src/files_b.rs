//! What the Files journeys of group B share: tiny Windows PE programs, PNG artwork and dialogs.

use crate::{Compositor, Journey};
use stilra_image_api::Image;
use stilra_image_encode::Png;

/// Offset of the `.rsrc` payload in the file and its address when loaded.
const RSRC_RAW: usize = 0x400;
const RSRC_RVA: u32 = 0x1000;
/// Directory entry offset flag: the target is another directory, not a data leaf.
pub const LEAF: u32 = 0x8000_0000;
/// Icon side in pixels.
pub const SIDE: usize = 24;

fn le16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn le32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

/// A solid `SIDE` x `SIDE` PNG of `0xRRGGBB`.
pub fn solid_png(color: u32) -> Vec<u8> {
    let image = Image {
        width: SIDE,
        height: SIDE,
        pixels: vec![0xff00_0000 | color; SIDE * SIDE],
    };

    Png::encode(&image).expect("encode fixture png")
}

/// A `width` x `height` PNG whose left half is `0xRRGGBB` `left` and right half `right`.
pub fn halves_png(width: usize, height: usize, left: u32, right: u32) -> Vec<u8> {
    let pixels = (0..width * height)
        .map(|i| 0xff00_0000 | if i % width < width / 2 { left } else { right })
        .collect();

    Png::encode(&Image {
        width,
        height,
        pixels,
    })
    .expect("encode fixture png")
}

/// A smooth dusk landscape for renders: a sky gradient, a sun and three hill ridges.
pub fn landscape_png(width: usize, height: usize) -> Vec<u8> {
    use std::f64::consts::PI;

    let (span, rise) = (width as f64, height as f64);
    let mut pixels = Vec::with_capacity(width * height);

    for row in 0..height {
        for column in 0..width {
            let (across, down) = (column as f64 / span, row as f64 / rise);
            let sun =
                (-(((across - 0.78).powi(2) + ((down - 0.28) * rise / span).powi(2)) * 90.0)).exp();
            let mut color = [
                110.0 + 120.0 * down + 120.0 * sun,
                120.0 + 50.0 * down + 110.0 * sun,
                150.0 - 10.0 * down + 40.0 * sun,
            ];

            for (ridge, shade) in [(0.0, 90.0), (1.0, 60.0), (2.0, 30.0)] {
                let wave = across * (5.0 + ridge) * PI + ridge;
                let edge = 0.58 + 0.12 * ridge + 0.05 * wave.sin();
                // Distance to the ridge in pixels, so its edge is antialiased.
                let slope = 0.05 * (5.0 + ridge) * PI * wave.cos() * rise / span;
                let cover = ((down - edge) * rise / slope.hypot(1.0) + 0.5).clamp(0.0, 1.0);
                let hill = [shade * 0.7, shade * 0.9, shade * 1.4];
                color = std::array::from_fn(|i| color[i] + (hill[i] - color[i]) * cover);
            }

            let [red, green, blue] = color.map(|channel| channel.clamp(0.0, 255.0) as u32);
            pixels.push(0xff00_0000 | red << 16 | green << 8 | blue);
        }
    }

    Png::encode(&Image {
        width,
        height,
        pixels,
    })
    .expect("encode fixture png")
}

/// A 32-bit DIB icon image: pixels bottom-up BGRA, then the 1-bit AND mask.
pub fn dib_icon(color: u32) -> Vec<u8> {
    let [_, r, g, b] = color.to_be_bytes();
    let pixels = [b, g, r, 255].repeat(SIDE * SIDE);
    let mut out = Vec::new();
    le32(&mut out, 40);
    out.extend_from_slice(&(SIDE as i32).to_le_bytes());
    out.extend_from_slice(&(SIDE as i32 * 2).to_le_bytes());
    le16(&mut out, 1);
    le16(&mut out, 32);
    le32(&mut out, 0);
    le32(&mut out, pixels.len() as u32);
    out.extend_from_slice(&[0; 16]);
    out.extend(pixels);
    out.extend(vec![0; 4 * SIDE]);

    out
}

/// A resource directory with `entries` id entries.
pub fn directory(entries: &[(u32, u32)]) -> Vec<u8> {
    let mut out = vec![0; 12];
    le16(&mut out, 0);
    le16(&mut out, entries.len() as u16);

    for &(key, value) in entries {
        le32(&mut out, key);
        le32(&mut out, value);
    }

    out
}

/// Resource section: root, type dirs, name dirs, language dirs, data entries, payloads.
pub fn resource_tree(image: &[u8]) -> Vec<u8> {
    let mut group = Vec::new();
    le16(&mut group, 0);
    le16(&mut group, 1);
    le16(&mut group, 1);
    group.extend_from_slice(&[SIDE as u8, SIDE as u8, 0, 0]);
    le16(&mut group, 1);
    le16(&mut group, 32);
    le32(&mut group, image.len() as u32);
    le16(&mut group, 1);
    // Directory sizes: root 32, four single-entry dirs 24, two data entries 16.
    let (icon_names, group_names, icon_lang, group_lang, icon_leaf, group_leaf) =
        (32, 56, 80, 104, 128, 144);
    let payload = 160;
    let icon_at = payload + group.len() + (group.len().wrapping_neg() % 8);
    let mut tree = directory(&[(3, LEAF | icon_names), (14, LEAF | group_names)]);
    tree.extend(directory(&[(1, LEAF | icon_lang)]));
    tree.extend(directory(&[(1, LEAF | group_lang)]));
    tree.extend(directory(&[(0x409, icon_leaf)]));
    tree.extend(directory(&[(0x409, group_leaf)]));

    for (at, len) in [(icon_at, image.len()), (payload, group.len())] {
        le32(&mut tree, RSRC_RVA + at as u32);
        le32(&mut tree, len as u32);
        le32(&mut tree, 0);
        le32(&mut tree, 0);
    }

    assert_eq!(tree.len(), payload, "resource directories");
    tree.extend(group);
    tree.resize(icon_at, 0);
    tree.extend_from_slice(image);

    tree
}

/// Waits until the screen stops changing (one implementation for both Files groups).
pub use crate::files_a::settle as settled;

/// A PE32+ file with one `.rsrc` section holding `resources`; `declared` overrides the
/// size the data directory claims.
pub fn pe(resources: &[u8], declared: Option<u32>) -> Vec<u8> {
    let mut header = b"MZ".to_vec();
    header.resize(0x3c, 0);
    le32(&mut header, 0x80);
    header.resize(0x80, 0);
    header.extend_from_slice(b"PE\0\0");
    let mut optional = Vec::new();
    le16(&mut optional, 0x20b);
    optional.resize(2 + 106, 0);
    le32(&mut optional, 16);

    for index in 0..16 {
        let (rva, size) = if index == 2 && !resources.is_empty() {
            (RSRC_RVA, declared.unwrap_or(resources.len() as u32))
        } else {
            (0, 0)
        };
        le32(&mut optional, rva);
        le32(&mut optional, size);
    }

    le16(&mut header, 0x8664);
    le16(&mut header, 1);
    header.extend_from_slice(&[0; 12]);
    le16(&mut header, optional.len() as u16);
    le16(&mut header, 0x22);
    header.extend(optional);
    header.extend_from_slice(b".rsrc\0\0\0");
    le32(&mut header, resources.len() as u32);
    le32(&mut header, RSRC_RVA);
    le32(&mut header, resources.len() as u32);
    le32(&mut header, RSRC_RAW as u32);
    header.extend_from_slice(&[0; 12]);
    le32(&mut header, 0x4000_0040);
    header.resize(RSRC_RAW, 0);
    header.extend_from_slice(resources);

    header
}

/// Opens Properties of the selection on its first tab, ready for keys. The app logs the frame
/// while it paints, before the window exists for the compositor, so keys sent at that point
/// still reach the main window.
pub fn open_properties<C: Compositor>(journey: &mut Journey<C>, app: usize) {
    let main = journey.focused();
    journey.key("Alt+Return");
    crate::files_a::until_logged(journey, app, "files-properties-frame tab=General");
    journey.until("Properties to take the keyboard", |j| {
        j.focused().is_some_and(|window| Some(window) != main)
    });
}
