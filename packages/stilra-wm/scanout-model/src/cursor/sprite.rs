//! The sprite pre-encoded with the frame transform.
use wm_view_model::output_color::OutputColor;

/// Colours whose output codes identify the frame transform: reference white (so the
/// white ease), greys, primaries. A sprite re-encodes when any of them moves.
pub const PROBES: [u32; 6] = [
    0x00ff_ffff,
    0x0080_8080,
    0x0020_2020,
    0x00ff_0000,
    0x0000_ff00,
    0x0000_00ff,
];

/// Premultiplied ARGB `pixels` as the frame transform shows them: un-premultiply,
/// encode to output codes, re-premultiply. `encode` is `OutputColor::encode` (XRGB8888
/// in, XRGB2101010 out); alpha stays, as the plane blends premultiplied in PQ space.
pub fn encode_sprite(pixels: &[u32], encode: &dyn Fn(&[u32], &mut [u32])) -> Vec<u32> {
    let straight: Vec<u32> = pixels
        .iter()
        .map(|&p| {
            let a = p >> 24;

            if a == 0 {
                return 0;
            }

            let un = |shift: u32| ((((p >> shift) & 0xff) * 255 + a / 2) / a).min(255);

            (un(16) << 16) | (un(8) << 8) | un(0)
        })
        .collect();
    let mut codes = vec![0; pixels.len()];
    encode(&straight, &mut codes);

    pixels
        .iter()
        .zip(&codes)
        .map(|(&p, &code)| {
            let a = p >> 24;
            let out = |shift: u32| {
                let ten = (code >> shift) & 0x3ff;

                ((ten * 255 + 511) / 1023 * a + 127) / 255
            };

            (a << 24) | (out(20) << 16) | (out(10) << 8) | out(0)
        })
        .collect()
}

pub fn probes(color: &OutputColor) -> [u32; PROBES.len()] {
    let mut out = [0; PROBES.len()];
    color.encode(&PROBES, &mut out);

    out
}
