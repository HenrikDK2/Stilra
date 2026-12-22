use super::*;

#[test]
fn copied_rgb_preserves_alpha_padding_and_uncopied_pixels() {
    let source = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let expected = [3, 2, 1, 4, 5, 6, 7, 8, 11, 10, 9, 12, 13, 14, 15, 16];
    let mut image = Image::unmapped_for_test();
    for format in [*b"XB24", *b"AB24", *b"XR24", *b"AR24", *b"XR30", *b"AR30"] {
        image.format = format;
        let mut pixels = source;
        image.normalize_channels(&mut pixels[..12], 8, 4, 2);
        let swapped = format[1] == b'B';
        assert_eq!(pixels, if swapped { expected } else { source });

        let mut packed = source;
        image.normalize_channels(&mut packed, 8, 8, 1);
        assert_eq!(
            &packed[..8],
            if swapped {
                &[3, 2, 1, 4, 7, 6, 5, 8]
            } else {
                &source[..8]
            }
        );
        assert_eq!(&packed[8..], &source[8..]);
    }
}

#[test]
fn abgr_ten_bit_words_exchange_red_and_blue() {
    for format in [*b"XB30", *b"AB30"] {
        let mut image = Image::unmapped_for_test();
        image.format = format;
        let word = 3u32 << 30 | 0x155 << 20 | 0x2aa << 10 | 0x0f3;
        let mut pixels = [word.to_le_bytes(), word.to_le_bytes()].concat();
        image.normalize_channels(&mut pixels, 8, 4, 1);
        let swapped = 3u32 << 30 | 0x0f3 << 20 | 0x2aa << 10 | 0x155;
        assert_eq!(u32::from_le_bytes(pixels[..4].try_into().unwrap()), swapped);
        assert_eq!(u32::from_le_bytes(pixels[4..].try_into().unwrap()), word);
    }
}
