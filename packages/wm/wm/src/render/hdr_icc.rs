//! PQ input and output code tables around the display's multidimensional ICC correction.

use super::{output_color::OutputColor, visibility};
use crate::state::State;
use stilra_color::{IccProfile, pq_decode, pq_encode};

const PQ_CODES: usize = 1024;
const ENCODE_SIZE: usize = 16_384;

pub(super) struct HdrIcc {
    profile: IccProfile,
    decode: [f32; PQ_CODES],
    encode: Vec<u16>,
}

impl HdrIcc {
    pub fn new(profile: IccProfile, peak: f32) -> Option<Self> {
        let peak = peak.clamp(1., 10_000.);

        profile.has_lut().then(|| Self {
            profile,
            decode: std::array::from_fn(|code| {
                let light = pq_decode(code as f32 / (PQ_CODES - 1) as f32);
                (light / peak).clamp(0., 1.).powf(1. / 2.2)
            }),
            encode: (0..ENCODE_SIZE)
                .map(|code| {
                    let light = (code as f32 / (ENCODE_SIZE - 1) as f32).powf(2.2) * peak;
                    (pq_encode(light) * (PQ_CODES - 1) as f32).round() as u16
                })
                .collect(),
        })
    }

    pub fn profile(&self) -> &IccProfile {
        &self.profile
    }

    fn pixel(&self, word: u32) -> u32 {
        let input = [20, 10, 0].map(|shift| self.decode[(word >> shift) as usize & (PQ_CODES - 1)]);
        let result = self.profile.correct_rgb(input, true);
        let [red, green, blue] = result.map(|value| {
            let index = (value * (ENCODE_SIZE - 1) as f32).round() as usize;
            u32::from(self.encode[index.min(ENCODE_SIZE - 1)])
        });

        (word & 0xc000_0000) | red << 20 | green << 10 | blue
    }
}

/// Correct each damaged pixel once, after the last linear-light blend.
pub(super) fn convert(state: &mut State) {
    let Some(OutputColor {
        pixels,
        icc: Some(icc),
        ..
    }) = state.output_color.as_deref_mut()
    else {
        return;
    };

    for (index, rect) in state.dirty.iter().enumerate() {
        for area in visibility::pieces(rect, &[], state.dirty.previous(index)) {
            let mut previous = None;
            let mut corrected = 0;

            for y in area.y..area.y + area.h {
                let start = y as usize * state.w as usize + area.x as usize;

                for word in &mut pixels[start..start + area.w as usize] {
                    if previous != Some(*word) {
                        previous = Some(*word);
                        corrected = icc.pixel(*word);
                    }

                    *word = corrected;
                }
            }
        }
    }
}
