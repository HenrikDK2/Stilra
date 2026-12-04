const fn noise() -> [i16; 256] {
    let mut tile = [0; 256];
    let mut state = 0x7d521u32;
    let mut i = 0;
    while i < 256 {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        tile[i] = (state >> 28) as i16 - 8;
        i += 1;
    }
    tile
}
const NOISE: [i16; 256] = noise();

pub fn apply(pixels: &mut Vec<[u8; 4]>, strength: u8, phases: i32) {
    let width = super::blur::TILE as usize;
    if phases == 2 {
        let original = pixels.len();
        pixels.resize(original * 2, [255; 4]);
        for row in (0..original / width).rev() {
            for phase in 0..2 {
                pixels.copy_within(row * width..(row + 1) * width, (row * 2 + phase) * width);
            }
        }
    }
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let row = i / width;
        let y = if phases == 2 { row % 2 } else { row % 16 };
        let tone = 192 + NOISE[y * 16 + i % 16];
        for v in &mut pixel[..3] {
            *v = ((i32::from(*v) * i32::from(100 - strength)
                + i32::from(tone) * i32::from(strength)
                + 50)
                / 100) as u8;
        }
    }
}
