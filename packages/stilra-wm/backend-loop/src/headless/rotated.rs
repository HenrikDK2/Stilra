//! Write the native output rows from the upright Vulkan canvas.

use super::{io, write_codes};
use std::io::Write;
use wm_gpu_frame::dump::GpuDumpState;
use wm_state::State;

pub(super) fn dump(out: &mut impl Write, state: &mut State) -> io::Result<()> {
    let pixels = state.dump_gpu()?.ok_or_else(super::no_frame)?;
    // HDR: every output as ten-bit codes (`dump_gpu` widens mixed SDR outputs).
    let pq = state.render.output_color.is_some();
    let mut outputs: Vec<_> = state.outputs.iter().collect();
    // perf-ok: stable sort keeps the output list order for outputs sharing a column.
    outputs.sort_by_key(|output| output.canvas.x);
    let width: i32 = outputs.iter().map(|output| output.native_size().0).sum();
    let height = outputs
        .iter()
        .map(|output| output.native_size().1)
        .max()
        .expect("a dump has at least one output");
    let max = if pq { 1023 } else { 255 };
    writeln!(out, "P6\n{width} {height}\n{max}")?;

    for y in 0..height {
        for output in &outputs {
            let (width, height) = output.native_size();
            let area = output.canvas;

            for x in 0..width {
                if y >= height {
                    out.write_all(&[0; 6][..if pq { 6 } else { 3 }])?;
                    continue;
                }

                let (x, y) = output.transform.point((x, y), (width - 1, height - 1));
                let index = ((y + area.y) * state.w + x + area.x) as usize;
                let pixel = &pixels[index * 4..][..4];

                if pq {
                    let word = u32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
                    write_codes(out, std::iter::once(word))?;
                } else {
                    write_rgb(out, [pixel[2], pixel[1], pixel[0]], pq)?;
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
