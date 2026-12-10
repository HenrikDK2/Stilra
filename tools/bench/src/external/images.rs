//! Image fixtures of the thumbnail benchmark: a gradient PNG and a flat grayscale JPEG
//! (ports of `sample_png`, `flat_jpeg` and frame_pixels.rgb_png).

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;

    for byte in bytes {
        crc ^= u32::from(*byte);

        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }

    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut low, mut high) = (1_u32, 0_u32);

    for byte in bytes {
        low = (low + u32::from(*byte)) % 65_521;
        high = (high + low) % 65_521;
    }

    (high << 16) | low
}

/// A zlib stream of stored (uncompressed) deflate blocks.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut blocks = data.chunks(65_535).peekable();

    if data.is_empty() {
        out.extend([1, 0, 0, 0xFF, 0xFF]);
    }

    while let Some(block) = blocks.next() {
        let length = block.len() as u16;
        out.push(u8::from(blocks.peek().is_none()));
        out.extend(length.to_le_bytes());
        out.extend((!length).to_le_bytes());
        out.extend(block);
    }

    out.extend(adler32(data).to_be_bytes());

    out
}

fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut body = tag.to_vec();
    body.extend(data);
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend(&body);
    out.extend(crc32(&body).to_be_bytes());

    out
}

/// Encode packed eight-bit RGB rows as a PNG (stored deflate, so no compressor is needed).
pub fn rgb_png(width: usize, height: usize, rows: &[Vec<u8>]) -> Vec<u8> {
    let mut header = (width as u32).to_be_bytes().to_vec();
    header.extend((height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut data = Vec::new();

    for row in rows {
        data.push(0);
        data.extend(row);
    }

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(chunk(b"IHDR", &header));
    png.extend(chunk(b"IDAT", &zlib_stored(&data)));
    png.extend(chunk(b"IEND", &[]));

    png
}

/// The 337x167 gradient used for the PNG tiles.
pub fn sample_png() -> Vec<u8> {
    let (width, height) = (337, 167);
    let rows: Vec<Vec<u8>> = (0..height)
        .map(|y| {
            (0..width)
                .flat_map(|x| [(x % 256) as u8, y as u8, ((x + y) % 256) as u8])
                .collect()
        })
        .collect();

    rgb_png(width, height, &rows)
}

fn segment(marker: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![255, marker];
    out.extend(((data.len() + 2) as u16).to_be_bytes());
    out.extend(data);

    out
}

/// Baseline grayscale with zero DC deltas and AC end-of-block codes.
pub fn flat_jpeg(width: usize, height: usize) -> Vec<u8> {
    let mut huffman = vec![1];
    huffman.extend([0; 16]);
    let blocks = width.div_ceil(8) * height.div_ceil(8);
    let bits = blocks * 2;
    let mut data = vec![0; bits / 8];

    if !bits.is_multiple_of(8) {
        data.push(((1_u16 << (8 - bits % 8)) - 1) as u8);
    }

    let mut frame = vec![8];
    frame.extend((height as u16).to_be_bytes());
    frame.extend((width as u16).to_be_bytes());
    frame.extend([1, 1, 0x11, 0]);
    let mut tables = vec![0];
    tables.extend(&huffman);
    tables.push(0x10);
    tables.extend(&huffman);
    let mut quant = vec![0];
    quant.extend([1; 64]);
    let mut jpeg = vec![0xFF, 0xD8];
    jpeg.extend(segment(0xDB, &quant));
    jpeg.extend(segment(0xC0, &frame));
    jpeg.extend(segment(0xC4, &tables));
    jpeg.extend(segment(0xDA, &[1, 1, 0, 0, 0x3F, 0]));
    jpeg.extend(data);
    jpeg.extend([0xFF, 0xD9]);

    jpeg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_the_reference_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn png_has_signature_and_end_chunk() {
        let png = sample_png();

        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }

    #[test]
    fn jpeg_is_framed_and_sized() {
        let jpeg = flat_jpeg(16, 8);

        assert_eq!(&jpeg[..2], [0xFF, 0xD8]);
        assert_eq!(&jpeg[jpeg.len() - 2..], [0xFF, 0xD9]);
        assert!(jpeg.windows(2).any(|pair| pair == [0xFF, 0xC0]));
    }
}
