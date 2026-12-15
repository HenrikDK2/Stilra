mod events;
mod rotated;
mod stress;

pub use events::Events;

use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};

pub fn dump(path: &Path, s: &mut crate::state::State) -> io::Result<()> {
    let tmp = path.with_added_extension("tmp");
    let mut out = BufWriter::new(File::create(&tmp)?);
    if let Some(spec) =
        stilra_sys::fixture_var!("WM_TEST_STRESS").and_then(|s| s.into_string().ok())
    {
        stress::write(&mut out, s, &spec)?;
        out.flush()?;
        return std::fs::rename(tmp, path);
    }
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
    } else if s.render.output_color.is_some() {
        write!(out, "P6\n{w} {h}\n1023\n")?;
        // The Vulkan renderer keeps its PQ frame on the GPU.
        let bytes = s.dump_gpu()?.ok_or_else(no_frame)?;
        let words = bytes.as_chunks::<4>().0.iter();
        write_codes(&mut out, words.map(|word| u32::from_le_bytes(*word)))?;
    } else {
        write!(out, "P6\n{w} {h}\n255\n")?;
        let pixels = s.dump_gpu()?.ok_or_else(no_frame)?;

        for row in pixels.chunks_exact(w as usize * 4) {
            write_rgb(&mut out, row, &mut rgb)?;
        }
    }

    out.flush()?;

    std::fs::rename(tmp, path)
}

/// A dump with no frame Vulkan composed: nothing drew the output.
fn no_frame() -> io::Error {
    io::Error::other("no Vulkan frame to dump (no renderer)")
}

/// `WM_TEST_FRAMES_CURSOR`: while this path exists, HDR frame dumps include the pointer,
/// drawn by the GPU light pass, as on a plane-less KMS output.
pub(crate) fn frames_cursor() -> bool {
    #[cfg(feature = "testing")]
    if crate::testing::frames_cursor() {
        return true;
    }

    stilra_sys::test_var!("WM_TEST_FRAMES_CURSOR")
        .is_some_and(|path| std::path::Path::new(&path).exists())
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

/// A frame whose client buffer presents directly (Vulkan composes nothing): plans the
/// presentation and records the frame.
pub fn present_direct(s: &mut crate::state::State, measure: bool) {
    let start = measure.then(stilra_sys::time::monotonic_ns);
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
        // A fake KMS clock reports the frame with its flip instead.
        if !s.fake_kms_clock {
            s.lock_frame_shown(s.seq);
        }
    }
}
