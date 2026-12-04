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

pub fn finish(mut pixels: Vec<[u8; 4]>, strength: u8) -> Vec<[u8; 4]> {
    if strength == 0 {
        return pixels;
    }
    let width = super::blur::TILE as usize;
    if pixels.len() == width {
        pixels.reserve_exact(15 * width);
        for _ in 1..16 {
            pixels.extend_from_within(..width);
        }
    }
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let row = i / width;
        let y = row % 16;
        let tone = 192 + NOISE[y * 16 + i % 16];
        for v in &mut pixel[..3] {
            *v = ((i32::from(*v) * i32::from(100 - strength)
                + i32::from(tone) * i32::from(strength)
                + 50)
                / 100) as u8;
        }
    }
    pixels
}
