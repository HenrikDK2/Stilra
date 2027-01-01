//! HDR pointer on the cursor plane: when the plane may show it and the sprite
//! pre-encoded with the frame transform.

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

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use wm_scanout_model::cursor::encode_sprite;

    fn facts(hdr: bool, mixed: bool, icc: bool) -> ColorFacts {
        ColorFacts { hdr, mixed, icc }
    }

    #[stilra_unit::test]
    fn hdr_output_takes_the_plane_only_with_the_switch() {
        assert!(facts(true, false, false).plane_allowed(true));
        assert!(!facts(true, false, false).plane_allowed(false));
    }

    #[stilra_unit::test]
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

    #[stilra_unit::test]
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

    #[stilra_unit::test]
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
}
