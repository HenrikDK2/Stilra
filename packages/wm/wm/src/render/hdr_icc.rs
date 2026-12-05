//! PQ input and output code tables around the display's multidimensional ICC correction.

use super::{output_color::OutputColor, visibility};
use crate::state::State;
use std::sync::Arc;
use stilra_color::{IccProfile, pq_decode, pq_encode};
use stilra_sys::color_lut::Grid;
use wm_core::layout::Rect;

const PQ_CODES: usize = 1024;
const ENCODE_SIZE: usize = 16_384;

pub(super) struct HdrIcc {
    profile: IccProfile,
    pub(super) grid: Arc<Grid>,
    encode: Box<[u16; ENCODE_SIZE]>,
}

impl HdrIcc {
    pub fn new(profile: IccProfile, peak: f32) -> Option<Self> {
        let peak = peak.clamp(1., 10_000.);

        let (side, nodes) = profile.lut_grid(true)?;
        let signals: [f32; PQ_CODES] = std::array::from_fn(|code| {
            let light = pq_decode(code as f32 / (PQ_CODES - 1) as f32);
            (light / peak).clamp(0., 1.).powf(1. / 2.2)
        });
        let grid = Arc::new(Grid::new(side, nodes, &signals));

        Some(Self {
            profile,
            grid,
            encode: (0..ENCODE_SIZE)
                .map(|code| {
                    let light = (code as f32 / (ENCODE_SIZE - 1) as f32).powf(2.2) * peak;
                    (pq_encode(light) * (PQ_CODES - 1) as f32).round() as u16
                })
                .collect::<Vec<_>>()
                .into_boxed_slice()
                .try_into()
                .expect("PQ encoder table length"),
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
                    icc.grid.pq(rows, &icc.encode);
                    return;
                }

                for row in rows.chunks_exact_mut(stride) {
                    icc.grid.pq(&mut row[x..end], &icc.encode);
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
