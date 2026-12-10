mod events;
mod rotated;

pub use events::Events;

use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};

pub fn dump(path: &Path, s: &mut crate::state::State) -> io::Result<()> {
    let tmp = path.with_added_extension("tmp");
    let mut out = BufWriter::new(File::create(&tmp)?);
    let (w, h) = (s.w, s.h);
    let mut rgb = Vec::new();

    if s.outputs
        .iter()
        .any(|output| output.transform != stilra_scale::Transform::Normal)
    {
        rotated::dump(&mut out, s)?;
    } else if let Some(frame) = s.presented.clone() {
        let ten_bit = frame.ten_bit();
        let mut row = vec![0; w as usize * 4];
        writeln!(out, "P6\n{w} {h}\n{}", if ten_bit { 1023 } else { 255 })?;

        // A GPU dma-buf on a KMS plane has no CPU view; the dump copies it on the GPU.
        let gpu = frame
            .is_gpu()
            .then(|| s.read_lease(frame.buffer()).unwrap_or_default());
        let source = frame.source();
        let mut readable = true;

        for y in 0..h as usize {
            let width = row.len();

            if let Some(pixels) = &gpu {
                match pixels.get(y * width..(y + 1) * width) {
                    Some(copied) => row.copy_from_slice(copied),
                    None => row.fill(0),
                }
            } else if let Some(b) = &source
                && readable
                && !b.copy_rows((0, y), &mut row, width, width, 1)
            {
                frame.fault();
                readable = false;
                row.fill(0);
            }

            if ten_bit {
                for p in row.as_chunks::<4>().0 {
                    let word = u32::from_ne_bytes(*p);

                    for shift in [20, 10, 0] {
                        out.write_all(&(((word >> shift) & 1023) as u16).to_be_bytes())?;
                    }
                }
            } else {
                write_rgb(&mut out, &row, &mut rgb)?;
            }
        }
    } else if s.output_color.is_some() {
        write!(out, "P6\n{w} {h}\n1023\n")?;

        // The Vulkan renderer keeps its PQ frame on the GPU.
        if let Some(bytes) = s.dump_gpu()? {
            let words = bytes.as_chunks::<4>().0.iter();
            write_codes(&mut out, words.map(|word| u32::from_le_bytes(*word)))?;
        } else if s.mixed_hdr() {
            write_mixed(&mut out, s)?;
        } else if let Some(color) = &s.output_color {
            if s.veil_active() || !s.capture.indicator.strips.is_empty() || frames_cursor() {
                let mut pixels: Vec<_> = (&color.pixels).into_iter().copied().collect();

                for (area, alpha) in s.veil_areas(s.bounds()) {
                    for y in area.y..area.y + area.h {
                        let start = (y * w + area.x) as usize;
                        let end = start + area.w as usize;
                        crate::session::idle::shade_pq(
                            &mut pixels[start..end],
                            &s.shown_frame()[start * 4..end * 4],
                            alpha,
                            color,
                        );
                    }
                }

                for &strip in &s.capture.indicator.strips {
                    for (offset, width) in strip.rows(s.bounds(), w) {
                        pixels[offset..offset + width].fill(strip.pixel(true, true));
                    }
                }

                if frames_cursor() {
                    blend_cursor(s, color, &mut pixels);
                }

                write_codes(&mut out, pixels.into_iter())?;
            } else {
                write_codes(&mut out, (&color.pixels).into_iter().copied())?;
            }
        }
    } else {
        write!(out, "P6\n{w} {h}\n255\n")?;
        let displayed = s.dump_gpu()?.or_else(|| shaded_dump(s));
        let pixels = displayed.as_deref().unwrap_or(s.shown_frame());

        for row in pixels.chunks_exact(w as usize * 4) {
            write_rgb(&mut out, row, &mut rgb)?;
        }
    }

    out.flush()?;

    std::fs::rename(tmp, path)
}

/// `WM_TEST_FRAMES_CURSOR`: while this path exists, HDR frame dumps include the pointer,
/// drawn by the GPU light pass (Vulkan) or blended into the dump (software), as on a
/// plane-less KMS output.
pub(crate) fn frames_cursor() -> bool {
    #[cfg(feature = "testing")]
    if crate::testing::frames_cursor() {
        return true;
    }

    std::env::var_os("WM_TEST_FRAMES_CURSOR")
        .is_some_and(|path| std::path::Path::new(&path).exists())
}

/// Blends the pointer sprite over `pixels`, the frame's output codes.
fn blend_cursor(
    state: &crate::state::State,
    color: &crate::render::output_color::OutputColor,
    pixels: &mut [u32],
) {
    use crate::backend::sprite::{blend_sdr_row, blend_xr30_row, sdr_under, sprite_rect};

    let image = state.cursor.image();
    let (x, y) = state.hover.position;
    let sprite = sprite_rect(wm_core::layout::Rect::new(x as i32, y as i32, 1, 1), image);
    let shown = sprite.clip(state.bounds());
    let sdr_under = sdr_under(state, shown);
    let veil = state.veil_areas(shown).next().map_or(0, |(_, alpha)| alpha);
    let encode = |from: &[u32], to: &mut [u32]| color.encode(from, to);

    for y in shown.y..shown.y + shown.h {
        let start = (y * state.w + shown.x) as usize;
        let end = start + shown.w as usize;
        let first = (y - sprite.y) as usize * image.width as usize + (shown.x - sprite.x) as usize;
        let colors = &image.pixels[first..first + shown.w as usize];

        if sdr_under {
            let under = &state.shown_frame()[start * 4..end * 4];
            blend_sdr_row(colors, under, veil, &mut pixels[start..end], &encode);
        } else {
            blend_xr30_row(colors, &mut pixels[start..end], &encode);
        }
    }
}

fn write_rgb(out: &mut impl Write, bgra: &[u8], rgb: &mut Vec<u8>) -> io::Result<()> {
    rgb.resize(bgra.len() / 4 * 3, 0);

    for (destination, source) in rgb
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(bgra.as_chunks::<4>().0)
    {
        *destination = [source[2], source[1], source[0]];
    }

    out.write_all(rgb)
}

fn shaded_dump(state: &crate::state::State) -> Option<Vec<u8>> {
    if !state.veil_active() && state.capture.indicator.strips.is_empty() {
        return None;
    }

    let mut pixels = state.shown_frame().to_vec();

    for (area, alpha) in state.veil_areas(state.bounds()) {
        for y in area.y..area.y + area.h {
            let start = ((y * state.w + area.x) * 4) as usize;
            crate::session::idle::shade_rgb(&mut pixels[start..start + area.w as usize * 4], alpha);
        }
    }

    for &strip in &state.capture.indicator.strips {
        for (offset, width) in strip.rows(state.bounds(), state.w) {
            for pixel in pixels[offset * 4..(offset + width) * 4]
                .as_chunks_mut::<4>()
                .0
            {
                *pixel = strip.pixel(false, false).to_le_bytes();
            }
        }
    }

    Some(pixels)
}

/// A mixed dump uses ten bits per channel. SDR codes keep their transfer
/// function and are scaled to the PPM range.
fn write_mixed(out: &mut impl Write, state: &crate::state::State) -> io::Result<()> {
    let pq = state.output_color.as_ref().unwrap();
    let mut outputs: Vec<_> = state.outputs.iter().collect();
    outputs.sort_by_key(|output| output.canvas.x);
    let shaded_sdr = shaded_dump(state);
    let sdr = shaded_sdr.as_deref().unwrap_or_else(|| state.shown_frame());
    let veils: Vec<_> = outputs
        .iter()
        .map(|output| {
            state
                .veil_areas(output.canvas)
                .next()
                .map_or(0, |(_, alpha)| alpha)
        })
        .collect();
    let mut pq_row = Vec::new();

    for y in 0..state.h {
        for (output, alpha) in outputs.iter().zip(veils.iter().copied()) {
            let area = output.canvas;
            let start = (y * state.w + area.x) as usize;
            let end = start + area.w as usize;

            if y >= area.h {
                write_codes(out, std::iter::repeat_n(0, area.w as usize))?;
            } else if output.hdr && alpha == 0 && state.capture.indicator.strips.is_empty() {
                write_codes(out, pq.pixels[start..end].iter().copied())?;
            } else if output.hdr {
                pq_row.clear();
                pq_row.extend_from_slice(&pq.pixels[start..end]);

                if alpha != 0 {
                    let frame = &state.shown_frame()[start * 4..end * 4];
                    crate::session::idle::shade_pq(&mut pq_row, frame, alpha, pq);
                }

                for &strip in &state.capture.indicator.strips {
                    let row = wm_core::layout::Rect::new(area.x, y, area.w, 1);

                    for (offset, width) in strip.rows(row, area.w) {
                        pq_row[offset..offset + width].fill(strip.pixel(true, true));
                    }
                }

                write_codes(out, pq_row.iter().copied())?;
            } else {
                for pixel in sdr[start * 4..end * 4].as_chunks::<4>().0 {
                    for code in [pixel[2], pixel[1], pixel[0]] {
                        let sample = (u16::from(code) * 4) + (u16::from(code) >> 6);
                        out.write_all(&sample.to_be_bytes())?;
                    }
                }
            }
        }
    }

    Ok(())
}

/// Writes XRGB2101010 words as big-endian 16-bit PPM samples.
fn write_codes(out: &mut impl Write, words: impl Iterator<Item = u32>) -> io::Result<()> {
    for pixel in words {
        for shift in [20, 10, 0] {
            out.write_all(&(((pixel >> shift) & 1023) as u16).to_be_bytes())?;
        }
    }

    Ok(())
}

pub fn arm_callbacks(
    timer: &stilra_sys::event::Timer,
    tick: &mut u64,
    period: u64,
    pending: bool,
) -> io::Result<()> {
    if pending != (*tick != 0) {
        *tick = if pending {
            let now = stilra_sys::time::monotonic_ns();
            now + period - now % period
        } else {
            0
        };
        timer.set_at(*tick)?;
    }

    Ok(())
}

pub fn compose(s: &mut crate::state::State, measure: bool) {
    let start = measure.then(stilra_sys::time::monotonic_ns);

    if measure {
        s.backdrop.build_ns = 0;
    }

    let changed = if s.outputs.len() > 1
        && s.dirty.is_empty()
        && s.scanout.is_none()
        && s.present_path == Some(crate::render::direct::PresentPath::Compose)
    {
        false
    } else {
        s.prepare_present();
        s.scan_out_fake();
        s.compose()
    };

    if !s.fake_kms_clock {
        s.dma_release.submit();
        s.finish_dma_release();
    }

    if let Some(start) = start {
        let elapsed = stilra_sys::time::monotonic_ns() - start;

        if s.backdrop.build_ns > 0 {
            s.trace.push(crate::trace::Event::Number(
                "blur-bytes",
                s.backdrop.bytes() as u64,
            ));
            s.trace
                .push(crate::trace::Event::Number("blur-ns", s.backdrop.build_ns));
        }

        s.trace.push(crate::trace::Event::Number(
            if changed {
                "compose-ns"
            } else {
                "compose-idle-ns"
            },
            elapsed,
        ));
    }

    if changed {
        s.seq += 1;
        s.trace_frame(None, s.seq, false);
    }
}
