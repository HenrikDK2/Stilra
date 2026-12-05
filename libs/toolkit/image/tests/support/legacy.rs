pub const RED: u32 = 0xffff_0000;
pub const GREEN: u32 = 0xff00_ff00;
pub const BLUE: u32 = 0xff00_00ff;
pub const GIF: &[u8] = b"GIF89a\x04\0\x01\0\x80\0\0\xff\0\0\0\xff\0\
    \x21\xf9\x04\x01\0\0\x01\0\x2c\0\0\0\0\x04\0\x01\0\0\
    \x02\x01\x84\x01\x53\0\x3b";

pub fn dib(width: i32, height: i32, depth: u16, compression: u32, colors: u32) -> Vec<u8> {
    let mut bytes = vec![0; 40];
    bytes[..4].copy_from_slice(&40u32.to_le_bytes());
    bytes[4..8].copy_from_slice(&width.to_le_bytes());
    bytes[8..12].copy_from_slice(&height.to_le_bytes());
    bytes[12..14].copy_from_slice(&1u16.to_le_bytes());
    bytes[14..16].copy_from_slice(&depth.to_le_bytes());
    bytes[16..20].copy_from_slice(&compression.to_le_bytes());
    bytes[32..36].copy_from_slice(&colors.to_le_bytes());

    bytes
}

pub fn bmp(dib: &[u8], extra: &[u8], pixels: &[u8]) -> Vec<u8> {
    let offset = 14 + dib.len() + extra.len();
    let mut bytes = b"BM".to_vec();
    bytes.extend(((offset + pixels.len()) as u32).to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend((offset as u32).to_le_bytes());
    bytes.extend(dib);
    bytes.extend(extra);
    bytes.extend(pixels);

    bytes
}

pub fn ico(entries: &[((u8, u8), &[u8])]) -> Vec<u8> {
    let mut bytes = vec![0, 0, 1, 0];
    bytes.extend((entries.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * entries.len();

    for &((width, height), image) in entries {
        bytes.extend([width, height, 0, 0, 1, 0, 0, 0]);
        bytes.extend((image.len() as u32).to_le_bytes());
        bytes.extend((offset as u32).to_le_bytes());
        offset += image.len();
    }

    for &(_, image) in entries {
        bytes.extend(image);
    }

    bytes
}

pub const PALETTE: &[u8] = &[0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0];

pub fn rle4() -> Vec<u8> {
    bmp(
        &dib(5, 2, 4, 2, 3),
        PALETTE,
        &[5, 0x12, 0, 0, 0, 5, 0x01, 0x20, 0x10, 0, 0, 1],
    )
}

pub fn rle8() -> Vec<u8> {
    bmp(
        &dib(5, 2, 8, 1, 3),
        PALETTE,
        &[0, 2, 1, 0, 4, 2, 0, 0, 0, 5, 0, 1, 2, 0, 1, 0, 0, 1],
    )
}

pub fn bitfields() -> Vec<u8> {
    let masks = [0xf800u32, 0x07e0, 0x001f].map(u32::to_le_bytes).concat();
    bmp(
        &dib(3, -1, 16, 3, 0),
        &masks,
        &[0, 248, 224, 7, 31, 0, 0, 0],
    )
}

pub fn masked_icon() -> Vec<u8> {
    let mut bitmap = dib(2, 2, 24, 0, 0);
    bitmap.extend([0, 0, 255, 0, 255, 0, 0, 0]);
    bitmap.extend([0x40, 0, 0, 0]);

    ico(&[((2, 1), &bitmap)])
}
