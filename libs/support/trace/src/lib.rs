//! Journey and bench tracing: thread profiling and Chrome export with profile control.
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::PathBuf,
};

pub mod profile;

/// Bounded monotonic event recording with explicit file output.
///
/// ```no_run
/// use stilra_trace::Trace;
/// use std::io::Write;
///
/// let mut trace = Trace::new(Some("events.log".into()), 128)?;
/// trace.push("ready");
/// trace.write(|output, ns, event| writeln!(output, "{ns} {event}"))?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Trace<Event> {
    buf: Option<Vec<(u64, Event)>>,
    path: Option<PathBuf>,
    lost: bool,
}

impl<Event> Trace<Event> {
    /// Reserve storage at startup. A missing path disables recording.
    pub fn new(path: Option<PathBuf>, capacity: usize) -> io::Result<Self> {
        let mut buf = Vec::new();

        if path.is_some() {
            buf.try_reserve_exact(capacity).map_err(io::Error::other)?;
        }

        Ok(Self {
            buf: path.as_ref().map(|_| buf),
            path,
            lost: false,
        })
    }

    /// Whether events are recorded. Check before constructing costly events.
    pub fn enabled(&self) -> bool {
        self.buf.is_some()
    }

    /// Record an event if space remains. Report overflow when writing.
    pub fn push(&mut self, event: Event) {
        if let Some(buf) = &mut self.buf {
            if buf.len() < buf.capacity() {
                buf.push((stilra_sys::time::monotonic_ns(), event));
            } else {
                self.lost = true;
            }
        }
    }

    /// Write recorded events in order, then report any overflow.
    pub fn write(
        &self,
        mut format: impl FnMut(&mut BufWriter<File>, u64, &Event) -> io::Result<()>,
    ) -> io::Result<()> {
        if let (Some(path), Some(buf)) = (&self.path, &self.buf) {
            let mut out = BufWriter::new(File::create(path)?);

            for (ns, event) in buf {
                format(&mut out, *ns, event)?;
            }

            out.flush()?;

            if self.lost {
                return Err(io::Error::other("trace capacity exceeded"));
            }
        }

        Ok(())
    }
}
