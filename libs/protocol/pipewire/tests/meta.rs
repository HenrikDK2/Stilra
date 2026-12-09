//! Meta and chunk writers produce the exact `spa/include/spa/buffer` bytes.

use stilra_pipewire::Error;
use stilra_pipewire::abi::meta as layout;
use stilra_pipewire::meta::{CursorBitmap, CursorMeta, Region, write_cursor, write_damage};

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
