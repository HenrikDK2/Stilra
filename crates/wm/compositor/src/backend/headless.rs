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
