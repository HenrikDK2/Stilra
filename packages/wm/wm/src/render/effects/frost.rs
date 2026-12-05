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

    let strength = u16::from(strength);
    let inverse = 100 - strength;

    for (row, pixels) in pixels.chunks_exact_mut(width).enumerate() {
        let phase = (row % 16) * 16;
        let bias: [u16; 16] =
            std::array::from_fn(|i| (192 + NOISE[phase + i]) as u16 * strength + 50);
        for block in pixels.as_chunks_mut::<16>().0 {
            for (p, b) in block.iter_mut().zip(bias) {
                for channel in &mut p[..3] {
                    *channel = ((u16::from(*channel) * inverse + b) / 100) as u8;
                }
            }
        }
    }

    pixels
}
