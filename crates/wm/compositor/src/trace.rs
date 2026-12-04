use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::PathBuf,
};
pub enum Event {
    Key(u32, bool),
    Action(&'static str),
    Number(&'static str, u64),
}
pub struct Trace {
    buf: Option<Vec<(u64, Event)>>,
    path: Option<PathBuf>,
    lost: bool,
}
impl Trace {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            buf: path.as_ref().map(|_| Vec::with_capacity(1 << 18)),
            path,
            lost: false,
        }
    }
    pub fn push(&mut self, event: Event) {
        if let Some(buf) = &mut self.buf {
            if buf.len() < buf.capacity() {
                buf.push((wm_sys::time::monotonic_ns(), event))
            } else {
                self.lost = true
            }
        }
    }
    pub fn write(&self) -> io::Result<()> {
        if let (Some(path), Some(buf)) = (&self.path, &self.buf) {
            let mut out = BufWriter::new(File::create(path)?);
            for (ns, event) in buf {
                match event {
                    Event::Key(k, p) => writeln!(out, "{ns} key_in {k}:{}", u8::from(*p))?,
                    Event::Action(name) => writeln!(out, "{ns} action {name}")?,
                    Event::Number(k, n) => writeln!(out, "{ns} {k} {n}")?,
                }
            }
            out.flush()?;
            if self.lost {
                return Err(io::Error::other("trace capacity exceeded"));
            }
        }
        Ok(())
    }
}
