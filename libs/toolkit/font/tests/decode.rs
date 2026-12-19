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

fn find_table(bytes: &[u8], tag: &[u8; 4]) -> (usize, usize) {
    let count = u16::from_be_bytes(bytes[4..6].try_into().unwrap()) as usize;
    for i in 0..count {
        let rec = 12 + i * 16;
        if &bytes[rec..rec + 4] == tag {
            let offset = u32::from_be_bytes(bytes[rec + 8..rec + 12].try_into().unwrap()) as usize;
            let len = u32::from_be_bytes(bytes[rec + 12..rec + 16].try_into().unwrap()) as usize;
            return (offset, len);
        }
    }
    panic!("missing table {tag:?}");
}

#[test]
fn zero_height_wide_glyph_does_not_oom_or_panic() {
    let mut bytes = FONT.to_vec();
    let parsed = Font::parse(FONT).unwrap();
    let gid = parsed.glyph('A').unwrap() as usize;

    let (head_off, _) = find_table(&bytes, b"head");
    let (loca_off, _) = find_table(&bytes, b"loca");
    let (glyf_off, _) = find_table(&bytes, b"glyf");
    let loc_fmt = u16::from_be_bytes(bytes[head_off + 50..head_off + 52].try_into().unwrap());
    let (start, end) = if loc_fmt == 0 {
        let a = u16::from_be_bytes(
            bytes[loca_off + gid * 2..loca_off + gid * 2 + 2]
                .try_into()
                .unwrap(),
        ) as usize
            * 2;
        let b = u16::from_be_bytes(
            bytes[loca_off + (gid + 1) * 2..loca_off + (gid + 1) * 2 + 2]
                .try_into()
                .unwrap(),
        ) as usize
            * 2;
        (a, b)
    } else {
        let a = u32::from_be_bytes(
            bytes[loca_off + gid * 4..loca_off + gid * 4 + 4]
                .try_into()
                .unwrap(),
        ) as usize;
        let b = u32::from_be_bytes(
            bytes[loca_off + (gid + 1) * 4..loca_off + (gid + 1) * 4 + 4]
                .try_into()
                .unwrap(),
        ) as usize;
        (a, b)
    };
    assert!(end - start >= 18);

    // Replace glyph 'A' with a 1-contour horizontal segment: (0, 0) -> (30000, 0).
    let degenerate: [u8; 18] = [
        0, 1, // numberOfContours = 1
        0, 0, // xMin = 0
        0, 0, // yMin = 0
        0x75, 0x30, // xMax = 30000
        0, 0, // yMax = 0
        0, 1, // endPtsOfContours = [1]
        0, 0,    // instructionLength = 0
        0x31, // pt0: on-curve, x_same (dx=0), y_same (dy=0)
        0x21, // pt1: on-curve, 2-byte dx, y_same (dy=0)
        0x75, 0x30, // dx = +30000
    ];
    // Set unitsPerEm = 1 so at px = 1024.0, width is 30_720_000 while height == 0.
    // Without the zero-height guard, width * height == 0 bypasses MAX_MASK_PIXELS
    // and Scan::fill tries to allocate ~245 MiB for `self.row`.
    bytes[head_off + 18..head_off + 20].copy_from_slice(&1u16.to_be_bytes());
    bytes[glyf_off + start..glyf_off + start + degenerate.len()].copy_from_slice(&degenerate);

    let font = Font::parse(bytes).unwrap();
    let face = stilra_font::Face::new(&font, 1024.0, 400, false).unwrap();
    let bitmap = face.raster(gid as u16, 0, false).unwrap();
    assert_eq!(bitmap.mask.width, 0);
    assert_eq!(bitmap.mask.height, 0);
}
