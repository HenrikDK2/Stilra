//! HDR pointer on the cursor plane: when the plane may show it and the sprite
//! pre-encoded with the frame transform.

use crate::render::output_color::OutputColor;

/// Colours whose output codes identify the frame transform: reference white (so the
/// white ease), greys, primaries. A sprite re-encodes when any of them moves.
pub(super) const PROBES: [u32; 6] = [
    0x00ff_ffff,
    0x0080_8080,
    0x0020_2020,
    0x00ff_0000,
    0x0000_ff00,
    0x0000_00ff,
];

/// Facts deciding whether the plane may show the pointer on this output's colour state.
#[derive(Clone, Copy)]
pub(in crate::backend::kms) struct ColorFacts {
    pub hdr: bool,
    /// An SDR output shares the session with the HDR one.
    pub mixed: bool,
    /// The frame passes through the ICC grid after the transform; the sprite cannot.
    pub icc: bool,
}

impl ColorFacts {
    pub(in crate::backend::kms) fn of(state: &crate::state::State) -> Self {
        Self {
            hdr: state.render.output_color.is_some(),
            mixed: state.render.sdr_output.is_some(),
            icc: state
                .render
                .output_color
                .as_ref()
                .is_some_and(|output| output.needs_icc_pass()),
        }
    }

    /// [`Self::plane_allowed`] with the runtime switch read.
    pub(in crate::backend::kms) fn allowed(state: &crate::state::State) -> bool {
        Self::of(state).plane_allowed(hdr_plane_enabled())
    }

    /// An SDR output always takes the plane; an HDR one only with a pre-encoded sprite
    /// that matches what the frame would draw.
    /// `switch` is on unless `STILRA_HDR_CURSOR_PLANE=0`.
    pub(in crate::backend::kms) fn plane_allowed(self, switch: bool) -> bool {
        !self.hdr || (switch && !self.mixed && !self.icc)
    }
}

/// Default on; `STILRA_HDR_CURSOR_PLANE=0` is the A/B switch on hardware. On, the HDR pointer is
/// on the plane, pre-encoded, and motion composes no frame; `0` keeps it in the GPU light pass.
fn hdr_plane_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

    *ON.get_or_init(|| std::env::var("STILRA_HDR_CURSOR_PLANE").as_deref() != Ok("0"))
}

/// Premultiplied ARGB `pixels` as the frame transform shows them: un-premultiply,
/// encode to output codes, re-premultiply. `encode` is `OutputColor::encode` (XRGB8888
/// in, XRGB2101010 out); alpha stays, as the plane blends premultiplied in PQ space.
pub(super) fn encode_sprite(pixels: &[u32], encode: &dyn Fn(&[u32], &mut [u32])) -> Vec<u32> {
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

pub(super) fn probes(color: &OutputColor) -> [u32; PROBES.len()] {
    let mut out = [0; PROBES.len()];
    color.encode(&PROBES, &mut out);

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(hdr: bool, mixed: bool, icc: bool) -> ColorFacts {
        ColorFacts { hdr, mixed, icc }
    }

    #[test]
    fn hdr_output_takes_the_plane_only_with_the_switch() {
        assert!(facts(true, false, false).plane_allowed(true));
        assert!(!facts(true, false, false).plane_allowed(false));
    }

    #[test]
    fn plane_refused_where_the_sprite_cannot_match_the_frame() {
        assert!(
            !facts(true, false, false).plane_allowed(false),
            "switch off: in-pass, OutputColor refusal"
        );
        assert!(
            !facts(true, true, false).plane_allowed(true),
            "mixed SDR output"
        );
        assert!(!facts(true, false, true).plane_allowed(true), "ICC grid");
    }

    #[test]
    fn sdr_output_keeps_the_plane_whatever_the_switch() {
        assert!(facts(false, false, false).plane_allowed(false));
        assert!(facts(false, true, false).plane_allowed(true));
    }

    // Stand-in transform: 8-bit channel c -> 10-bit code 4c, white scaled by `white`/1023.
    fn encoder(white: u32) -> impl Fn(&[u32], &mut [u32]) {
        move |from, to| {
            for (f, t) in from.iter().zip(to) {
                let ch = |shift: u32| (((f >> shift) & 0xff) * white / 255).min(1023);

                *t = (ch(16) << 20) | (ch(8) << 10) | ch(0);
            }
        }
    }

    #[test]
    fn sprite_keeps_alpha_and_premultiplies_the_encoded_colour() {
        let opaque_white = 0xffff_ffff;
        let half_white = 0x8080_8080; // premultiplied 50 % white
        let clear = 0;
        let out = encode_sprite(&[opaque_white, half_white, clear], &encoder(1023));

        assert_eq!(out[0], 0xffff_ffff);
        assert_eq!(out[1] >> 24, 0x80);
        assert!((out[1] & 0xff).abs_diff(0x80) <= 1, "{:08x}", out[1]);
        assert_eq!(out[2], 0);
    }

    #[test]
    fn sprite_follows_the_reference_white() {
        let dim = encode_sprite(&[0xffff_ffff], &encoder(500))[0];
        let bright = encode_sprite(&[0xffff_ffff], &encoder(800))[0];

        assert!(dim & 0xff < bright & 0xff);
        assert_ne!(dim, bright);
    }
}
