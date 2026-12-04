use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};
pub fn dump(path: &Path, w: i32, h: i32, pixels: &[u8]) -> io::Result<()> {
    let tmp = path.with_added_extension("tmp");
    let mut out = BufWriter::new(File::create(&tmp)?);
    write!(out, "P6\n{w} {h}\n255\n")?;
    for p in pixels.as_chunks::<4>().0 {
        out.write_all(&[p[2], p[1], p[0]])?
    }
    out.flush()?;
    std::fs::rename(tmp, path)
}

pub fn compose(s: &mut crate::state::State, measure: bool) {
    let start = measure.then(wm_sys::time::monotonic_ns);
    if measure {
        s.backdrop.build_ns = 0;
    }
    let changed = s.compose();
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
