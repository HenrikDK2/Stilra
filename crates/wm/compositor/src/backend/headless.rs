use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};
pub fn dump(path: &Path, s: &crate::state::State) -> io::Result<()> {
    let tmp = path.with_added_extension("tmp");
    let mut out = BufWriter::new(File::create(&tmp)?);
    let (w, h) = (s.w, s.h);
    if let Some(color) = &s.output_color {
        write!(out, "P6\n{w} {h}\n1023\n")?;
        for &pixel in &color.pixels {
            for shift in [20, 10, 0] {
                out.write_all(&(((pixel >> shift) & 1023) as u16).to_be_bytes())?;
            }
        }
    } else {
        write!(out, "P6\n{w} {h}\n255\n")?;
        for p in s.frame.as_chunks::<4>().0 {
            out.write_all(&[p[2], p[1], p[0]])?
        }
    }
    out.flush()?;
    std::fs::rename(tmp, path)
}

pub fn arm_callbacks(
    timer: &wm_sys::event::Timer,
    tick: &mut u64,
    period: u64,
    pending: bool,
) -> io::Result<()> {
    if pending != (*tick != 0) {
        *tick = if pending {
            let now = wm_sys::time::monotonic_ns();
            now + period - now % period
        } else {
            0
        };
        timer.set_at(*tick)?;
    }
    Ok(())
}

pub fn compose(s: &mut crate::state::State, measure: bool) {
    let start = measure.then(wm_sys::time::monotonic_ns);
    if measure {
        s.backdrop.build_ns = 0;
    }
    let changed = s.compose();
    s.dma_release.submit();
    s.finish_dma_release();
    if let Some(start) = start {
        let elapsed = wm_sys::time::monotonic_ns() - start;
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
        s.trace.push(crate::trace::Event::Number("frame", s.seq));
    }
}
