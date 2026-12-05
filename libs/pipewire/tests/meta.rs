//! Meta and chunk writers produce the exact `spa/include/spa/buffer` bytes.

use stilra_pipewire::Error;
use stilra_pipewire::abi::meta as layout;
use stilra_pipewire::meta::{
    Chunk, CursorBitmap, CursorMeta, HeaderMeta, Point, Region, write_chunk, write_crop,
    write_cursor, write_damage, write_header,
};

fn words(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn region(x: i32, y: i32, width: u32, height: u32) -> Region {
    Region {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn header_is_byte_exact() {
    let mut area = [0xaa; layout::HEADER_SIZE];
    let header = HeaderMeta {
        flags: layout::HEADER_FLAG_CORRUPTED,
        offset: 5,
        pts: -2,
        dts_offset: 3,
        seq: 0x0102_0304_0506_0708,
    };

    write_header(&mut area, &header).unwrap();

    let mut expected = words(&[2, 5]);
    expected.extend((-2i64).to_le_bytes());
    expected.extend(3i64.to_le_bytes());
    expected.extend(0x0102_0304_0506_0708u64.to_le_bytes());
    assert_eq!(area.to_vec(), expected);

    assert_eq!(write_header(&mut [0; 31], &header), Err(Error::Truncated));
}

#[test]
fn crop_is_byte_exact() {
    let mut area = [0; layout::REGION_SIZE];

    write_crop(&mut area, region(-1, 2, 640, 480)).unwrap();

    assert_eq!(area.to_vec(), words(&[u32::MAX, 2, 640, 480]));
}

#[test]
fn damage_fitting_regions_get_end_marker() {
    let mut area = [0xff; 4 * layout::REGION_SIZE];
    let damage = [region(1, 2, 3, 4), region(0, 0, 0, 9), region(5, 6, 7, 8)];

    assert_eq!(write_damage(&mut area, &damage), Ok(2));

    let mut expected = words(&[1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0]);
    expected.extend([0xff; layout::REGION_SIZE]);
    assert_eq!(area.to_vec(), expected);
}

#[test]
fn damage_filling_capacity_has_no_marker() {
    let mut area = [0; 2 * layout::REGION_SIZE];
    let damage = [region(1, 1, 1, 1), region(2, 2, 2, 2)];

    assert_eq!(write_damage(&mut area, &damage), Ok(2));
    assert_eq!(area.to_vec(), words(&[1, 1, 1, 1, 2, 2, 2, 2]));
}

#[test]
fn damage_overflow_becomes_bounding_box() {
    let mut area = [0xff; 2 * layout::REGION_SIZE];
    let damage = [
        region(10, 20, 5, 5),
        region(-4, 30, 2, 2),
        region(0, 0, 1, 1),
    ];

    assert_eq!(write_damage(&mut area, &damage), Ok(1));

    let left = -4i32 as u32;
    assert_eq!(area.to_vec(), words(&[left, 0, 19, 32, 0, 0, 0, 0]));
}

#[test]
fn empty_damage_writes_only_the_marker() {
    let mut area = [0xff; layout::REGION_SIZE];

    assert_eq!(write_damage(&mut area, &[]), Ok(0));
    assert_eq!(area, [0; layout::REGION_SIZE]);
    assert_eq!(write_damage(&mut [0; 15], &[]), Err(Error::Truncated));
}

#[test]
fn cursor_with_image_returns_pixel_area() {
    let mut area = vec![0; layout::CURSOR_SIZE + layout::BITMAP_SIZE + 2 * 8];
    let cursor = CursorMeta {
        id: 1,
        flags: 0,
        position: Point { x: 100, y: -5 },
        hotspot: Point { x: 3, y: 4 },
    };

    let bitmap = CursorBitmap::Image {
        format: 8,
        width: 2,
        height: 2,
        stride: 8,
    };

    let pixels = write_cursor(&mut area, &cursor, bitmap).unwrap();
    assert_eq!(pixels.len(), 16);
    pixels.fill(0x11);

    let mut expected = words(&[1, 0, 100, -5i32 as u32, 3, 4, 28]);
    expected.extend(words(&[8, 2, 2, 8, 20]));
    expected.extend([0x11; 16]);
    assert_eq!(area, expected);
}

#[test]
fn cursor_without_bitmap_and_hidden_cursor() {
    let mut area = vec![0xff; layout::CURSOR_SIZE + layout::BITMAP_SIZE];
    let cursor = CursorMeta {
        id: 7,
        ..CursorMeta::default()
    };

    let pixels = write_cursor(&mut area, &cursor, CursorBitmap::Unchanged).unwrap();
    assert!(pixels.is_empty());
    assert_eq!(area[..layout::CURSOR_SIZE], words(&[7, 0, 0, 0, 0, 0, 0]));

    let hidden = CursorBitmap::Hidden { format: 8 };
    write_cursor(&mut area, &cursor, hidden).unwrap();

    let mut expected = words(&[7, 0, 0, 0, 0, 0, 28]);
    expected.extend(words(&[8, 0, 0, 0, 0]));
    assert_eq!(area, expected);
}

#[test]
fn cursor_image_too_large_fails_without_writing() {
    let mut area = vec![0; layout::CURSOR_SIZE + layout::BITMAP_SIZE + 15];
    let bitmap = CursorBitmap::Image {
        format: 8,
        width: 2,
        height: 2,
        stride: 8,
    };

    let result = write_cursor(&mut area, &CursorMeta::default(), bitmap);
    assert_eq!(result.err(), Some(Error::Truncated));
    assert!(area.iter().all(|&byte| byte == 0));

    let huge = CursorBitmap::Image {
        format: 8,
        width: u32::MAX,
        height: u32::MAX,
        stride: u32::MAX,
    };

    assert!(write_cursor(&mut area, &CursorMeta::default(), huge).is_err());
}

#[test]
fn chunk_is_byte_exact() {
    let mut target = [0; 16];
    let chunk = Chunk {
        offset: 0,
        size: 4096,
        stride: 256,
        flags: 1,
    };

    write_chunk(&mut target, &chunk).unwrap();

    assert_eq!(target.to_vec(), words(&[0, 4096, 256, 1]));
    assert_eq!(write_chunk(&mut [0; 15], &chunk), Err(Error::Truncated));
}
