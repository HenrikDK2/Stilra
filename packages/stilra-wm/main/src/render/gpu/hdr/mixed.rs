//! Mixed HDR/SDR output dump widening for SDR outputs.

use crate::state::State;
use crate::state::access::AccessState as _;
use wm_core::layout::Rect;

/// Mixed outputs: the dump shows SDR outputs from the SDR target, each 8-bit code
/// widened to ten bits as the CPU path's mixed dump does. The share indicator is
/// display-only: the light pass draws it over HDR outputs' codes, never into the SDR
/// target (captures read it), so SDR outputs get it here.
pub(in super::super) fn widen_sdr_outputs(state: &State, codes: &mut [u8], sdr: &[u8]) {
    let width = state.w as usize;
    let wide = |code: u8| u32::from(code) * 4 + (u32::from(code) >> 6);
    let pack = |[blue, green, red, _]: [u8; 4]| wide(red) << 20 | wide(green) << 10 | wide(blue);

    for output in state.outputs.iter().filter(|output| !output.hdr) {
        let area = output.canvas.clip(state.bounds());
        widen_area(codes, sdr, width, area, &pack);

        for strip in &state.capture.indicator.strips {
            let rect = strip.rect.clip(area);
            let word = pack(strip.pixel(false, false).to_le_bytes()).to_le_bytes();

            for y in rect.y..rect.y + rect.h {
                let start = (y as usize * width + rect.x as usize) * 4;
                let row = codes.get_mut(start..start + rect.w.max(0) as usize * 4);

                for code in row.into_iter().flat_map(|row| row.as_chunks_mut::<4>().0) {
                    *code = word;
                }
            }
        }
    }
}

fn widen_area(
    codes: &mut [u8],
    sdr: &[u8],
    width: usize,
    area: Rect,
    pack: &dyn Fn([u8; 4]) -> u32,
) {
    for y in area.y..area.y + area.h {
        let start = (y as usize * width + area.x as usize) * 4;
        let end = start + area.w as usize * 4;
        let (Some(words), Some(pixels)) = (codes.get_mut(start..end), sdr.get(start..end)) else {
            continue;
        };

        for (word, pixel) in words
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(pixels.as_chunks::<4>().0)
        {
            *word = pack(*pixel).to_le_bytes();
        }
    }
}
