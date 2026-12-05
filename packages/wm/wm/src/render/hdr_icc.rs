//! Applies the display's ICC correction to composed PQ damage.

use super::{output_color::OutputColor, visibility};
use crate::state::State;
use stilra_color::{IccPq, IccProfile};
use wm_core::layout::Rect;

pub(super) struct HdrIcc {
    profile: IccProfile,
    pub(super) correction: IccPq,
}

impl HdrIcc {
    pub fn new(profile: IccProfile, peak: f32) -> Option<Self> {
        let correction = IccPq::new(&profile, peak)?;
        Some(Self {
            profile,
            correction,
        })
    }

    pub fn profile(&self) -> &IccProfile {
        &self.profile
    }
}

/// Correct each damaged pixel once, after the last linear-light blend.
pub(super) fn convert(state: &mut State) {
    let mixed = state.mixed_hdr();
    let bounds = Rect::new(0, 0, state.w, state.h);
    let heads = state
        .outputs
        .iter()
        .filter(|head| head.hdr)
        .map(|head| head.canvas);
    let targets = mixed
        .then_some(heads)
        .into_iter()
        .flatten()
        .chain((!mixed).then_some(bounds));
    let Some(OutputColor {
        pixels,
        icc: Some(icc),
        ..
    }) = state.output_color.as_deref_mut()
    else {
        return;
    };

    for (index, rect) in state.dirty.iter().enumerate() {
        let pieces = visibility::pieces(rect, &[], state.dirty.previous(index));
        let clipped =
            pieces.flat_map(|piece| targets.clone().map(move |target| piece.clip(target)));

        for area in clipped.filter(|area| area.w > 0 && area.h > 0) {
            let stride = state.w as usize;
            let top = area.y as usize;
            let x = area.x as usize;
            let end = x + area.w as usize;
            let band = &mut pixels[top * stride..(top + area.h as usize) * stride];
            let convert = |_, rows: &mut [u32]| {
                if x == 0 && end == stride {
                    icc.correction.apply(rows);
                    return;
                }

                for row in rows.chunks_exact_mut(stride) {
                    icc.correction.apply(&mut row[x..end]);
                }
            };

            if let Some((pool, min_rows)) = state
                .pixel_pool
                .as_ref()
                .zip(super::parallel::min_rows(area))
            {
                pool.run_rows_mut(band, stride, min_rows, convert);
            } else {
                convert(0, band);
            }
        }
    }
}
