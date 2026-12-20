#[test]
fn tiff_display_orientation() {
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    let tags: [(u16, u16, u32); 10] = [
        (256, 4, 2),
        (257, 4, 1),
        (258, 3, 8),
        (259, 3, 1),
        (262, 3, 1),
        (273, 4, 134),
        (274, 3, 6),
        (277, 3, 1),
        (278, 4, 1),
        (279, 4, 2),
    ];
    tiff.extend((tags.len() as u16).to_le_bytes());
    for (id, kind, value) in tags {
        tiff.extend(id.to_le_bytes());
        tiff.extend(kind.to_le_bytes());
        tiff.extend(1u32.to_le_bytes());
        tiff.extend(value.to_le_bytes());
    }
    tiff.extend(0u32.to_le_bytes());
    assert_eq!(tiff.len(), 134);
    tiff.extend([1, 100]);
    let image = stilra_image::decode(&tiff).unwrap();
    assert_eq!((image.width, image.height), (1, 2));
}
#[test]
fn netpbm_binary_carriage_return_uses_one_whitespace_before_first_unambiguous_byte() {
    let image = stilra_image::decode(b"P5\r1 1\r255\r\x0A").unwrap();
    assert_eq!(image.pixels, vec![0xff0a0a0a]);
}
#[test]
fn viewer_supports_portable_bitmap() {
    let pbm = [b"P1\n2 1\n0 1\n".as_slice(), b"P4\n2 1\n\x40"];
    let results = pbm.map(|b| stilra_image::decode(b).map(|p| p.pixels));
    assert_eq!(
        results,
        [
            Ok(vec![0xffffffff, 0xff000000]),
            Ok(vec![0xffffffff, 0xff000000])
        ]
    );
}

#[test]
fn bitmap_rows_are_byte_aligned_and_plain_bits_can_touch() {
    let plain = stilra_image::decode(b"P1\n3 2\n010 # first\n101").unwrap();
    let packed = stilra_image::decode(b"P4\n3 2\r\n\x5f\xa0").unwrap();
    assert_eq!(plain.pixels, packed.pixels);
    assert_eq!(&plain.pixels[..3], &[u32::MAX, 0xff000000, u32::MAX]);
}

#[test]
fn invalid_bits_and_truncated_rows_are_rejected() {
    for bad in [
        b"P1 2 1 02".as_slice(),
        b"P1 2 1 1",
        b"P4 9 1 \x80",
        b"P4 0 2 \x80",
        b"P4 99999999 99 \x80",
    ] {
        assert!(stilra_image::decode(bad).is_err());
    }
}
