use super::*;

/// A GIF of one row of palette indices in one data block, from LZW codes and their widths.
fn row(columns: u8, codes: &[(u8, u8)]) -> Vec<u8> {
    let (mut data, mut bits, mut count) = (Vec::new(), 0u32, 0);

    for &(code, width) in codes {
        bits |= u32::from(code) << count;
        count += width;

        while count >= 8 {
            data.push(bits as u8);
            bits >>= 8;
            count -= 8;
        }
    }

    if count > 0 {
        data.push(bits as u8);
    }

    let mut file = b"GIF89a".to_vec();
    file.extend([columns, 0, 1, 0, 0x81, 0, 0]);
    file.extend([0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3]);
    file.extend([0x2c, 0, 0, 0, 0, columns, 0, 1, 0, 0, 2, data.len() as u8]);
    file.extend(data);
    file.extend([0, 0x3b]);
    file
}

const CLEAR: (u8, u8) = (4, 3);

#[test]
fn a_missing_end_code_is_accepted_after_the_last_pixel() {
    let pixels = |file: &[u8]| decode(file).map(|image| image.pixels);
    // The bits left in the last byte would read as one more code.
    let three = [CLEAR, (0, 3), (1, 3), (2, 3)];
    assert_eq!(
        pixels(&row(3, &three)).unwrap(),
        [0xff00_0000, 0xff01_0101, 0xff02_0202]
    );

    // The last code fills its byte.
    let four = [CLEAR, (0, 3), (1, 3), (2, 3), (3, 4)];
    assert_eq!(pixels(&row(4, &four)).unwrap().len(), 4);

    let ended = [CLEAR, (0, 3), (1, 3), (2, 3), (5, 4)];
    assert_eq!(pixels(&row(3, &ended)), pixels(&row(3, &three)));
}

#[test]
fn frames_with_the_wrong_number_of_pixels_are_refused() {
    let codes = [CLEAR, (0, 3), (1, 3), (2, 3), (3, 4), (0, 4), (1, 4)];
    assert_eq!(decode(&row(3, &codes)).err(), Some("long GIF frame"));
    assert!(decode(&row(9, &codes)).is_err());
}

#[test]
fn tiny_frame_does_not_authorize_an_unbounded_canvas() {
    let mut bytes = row(1, &[CLEAR, (1, 3), (5, 3)]);
    bytes[6..10].copy_from_slice(&[0, 32, 0, 32]);
    assert_eq!(
        decode(&bytes).err(),
        Some("GIF image larger than its data allows")
    );
}

#[test]
fn canvas_expansion_limit_does_not_round_down_partial_bytes() {
    let mut bytes = row(1, &[CLEAR, (1, 3), (5, 3)]);
    // The logical canvas extends far beyond the one-pixel image. Exactly
    // 400 bytes remain after the LZW minimum code size in this fixture.
    bytes.resize(36 + 400, 0);
    bytes[6..8].copy_from_slice(&2731u16.to_le_bytes());
    bytes[8..10].copy_from_slice(&400u16.to_le_bytes());
    assert_eq!(decode(&bytes).unwrap().pixels.len(), 2731 * 400);
    bytes[6..8].copy_from_slice(&2732u16.to_le_bytes());
    assert_eq!(
        decode(&bytes).err(),
        Some("GIF image larger than its data allows")
    );
}
