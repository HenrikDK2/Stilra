//! Write the native output rows from the upright software or GPU canvas.

use super::{io, shaded_dump, write_codes};
use crate::State;
use std::io::Write;

pub(super) fn dump(out: &mut impl Write, state: &mut State) -> io::Result<()> {
    let gpu = state.dump_gpu()?;
    let pq = state.output_color.as_ref();
    let mixed = state.mixed_hdr();
    let shaded = (gpu.is_none() && (pq.is_none() || mixed))
        .then(|| shaded_dump(state))
        .flatten();
    let sdr = shaded.as_deref().unwrap_or_else(|| state.shown_frame());
    let mut outputs: Vec<_> = state.outputs.iter().collect();
    outputs.sort_by_key(|output| output.canvas.x);
    let width: i32 = outputs.iter().map(|output| output.native_size().0).sum();
    let height = outputs
        .iter()
        .map(|output| output.native_size().1)
        .max()
        .unwrap();
    let max = if pq.is_some() { 1023 } else { 255 };
    writeln!(out, "P6\n{width} {height}\n{max}")?;

    for y in 0..height {
        for output in &outputs {
            let (width, height) = output.native_size();
            let area = output.canvas;
            let veil = state.veil_areas(area).next().map_or(0, |(_, alpha)| alpha);

            for x in 0..width {
                if y >= height {
                    out.write_all(&[0; 6][..if pq.is_some() { 6 } else { 3 }])?;
                    continue;
                }

                let (x, y) = output.transform.point((x, y), (width - 1, height - 1));
                let index = ((y + area.y) * state.w + x + area.x) as usize;

                if let Some(pq) = pq.filter(|_| output.hdr || !mixed) {
                    let mut word = gpu.as_ref().map_or_else(
                        || pq.pixels[index..index + 1][0],
                        |bytes| u32::from_le_bytes(bytes[index * 4..][..4].try_into().unwrap()),
                    );

                    if gpu.is_none() && veil != 0 {
                        let frame = &state.shown_frame()[index * 4..][..4];
                        let word = std::slice::from_mut(&mut word);
                        crate::session::idle::shade_pq(word, frame, veil, pq);
                    }

                    if gpu.is_none() {
                        word = state
                            .capture
                            .indicator
                            .pixel_at(x + area.x, y + area.y, true, true)
                            .unwrap_or(word);
                    }

                    write_codes(out, std::iter::once(word))?;
                } else {
                    let pixels = gpu.as_deref().unwrap_or(sdr);
                    let pixel = &pixels[index * 4..][..4];
                    write_rgb(out, [pixel[2], pixel[1], pixel[0]], pq.is_some())?;
                }
            }
        }
    }

    Ok(())
}

fn write_rgb(out: &mut impl Write, rgb: [u8; 3], ten_bit: bool) -> io::Result<()> {
    if !ten_bit {
        return out.write_all(&rgb);
    }

    for code in rgb.map(u16::from) {
        out.write_all(&((code << 2) | (code >> 6)).to_be_bytes())?;
    }

    Ok(())
}
