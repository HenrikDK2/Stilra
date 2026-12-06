use stilra_font::Font;

const FONT: &[u8] = include_bytes!("fixtures/NotoSans.ttf");

#[test]
fn rejects_truncated_directories_and_out_of_bounds_table_ranges() {
    const DIRECTORY_START: usize = 12;
    const RECORD_SIZE: usize = 16;
    let count = u16::from_be_bytes(FONT[4..6].try_into().unwrap()) as usize;
    let directory_end = DIRECTORY_START + count * RECORD_SIZE;

    for end in 0..directory_end {
        assert!(Font::parse(&FONT[..end]).is_none(), "prefix length {end}");
    }

    let record = FONT[DIRECTORY_START..directory_end]
        .as_chunks::<RECORD_SIZE>()
        .0
        .iter()
        .position(|record| &record[..4] == b"cmap")
        .unwrap();
    let offset = DIRECTORY_START + record * RECORD_SIZE + 8;

    for field in [offset, offset + 4] {
        let mut bytes = FONT.to_vec();
        bytes[field..field + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(Font::parse(bytes).is_none());
    }
}

#[test]
fn cmap_handles_unmapped_scalar_boundaries() {
    let font = Font::parse(FONT).unwrap();
    assert!(font.glyph('é').is_some());
    assert_eq!(font.glyph('\0'), None);
    assert_eq!(font.glyph('\u{10ffff}'), None);
}
