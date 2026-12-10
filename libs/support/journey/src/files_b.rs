//! Fixtures the Files journeys of group B share: tiny Windows PE programs and PNG artwork.

use stilra_image::{Image, Png};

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

/// Waits until the screen stops changing: three consecutive polled frames are identical.
/// Apps are separate processes, so inputs and `frames` alone do not wait for their reaction.
pub fn settled(journey: &mut crate::Journey) {
    use crate::{Control, frame};

    let mut last: Option<crate::Frame> = None;
    let mut same = 0;
    journey.until("the screen to settle", |journey| {
        let frame = journey.frame();
        let area = [0, 0, frame.width as i32, frame.height as i32];
        let unchanged = last
            .as_ref()
            .is_some_and(|before| frame::max_difference(before, &frame, area) == 0);
        same = if unchanged { same + 1 } else { 0 };
        last = Some(frame);
        same >= 3
    });
}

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
