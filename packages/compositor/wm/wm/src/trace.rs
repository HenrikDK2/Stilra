use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::PathBuf,
};

pub enum Event {
    Dmabuf(u32, [u8; 4], u64, std::sync::Arc<str>, bool),
    HdrSurface(u32, &'static str),
    OutputColor(u16),
    Flip(bool),
    Present(crate::render::direct::PresentPath),
    Planes(crate::render::planes::Plan),
    ColorRepresentation(crate::handlers::color_representation::RepresentationChange),
    Color(crate::handlers::color_management::ColorChange),
    Float(u32, bool),
    Key(u32, bool),
    Config(&'static str),
    Action(&'static str),
    Number(&'static str, u64),
    /// Animation kind, window id, started (true) or finished (false).
    Animation(&'static str, u32, bool),
    Capture(crate::capture::CaptureEvent),
    Text(Box<str>),
    Protocol(crate::handlers::protocol_trace::ProtocolEvent),
}

pub struct Trace {
    buf: Option<Vec<(u64, Event)>>,
    path: Option<PathBuf>,
    lost: bool,
    #[cfg(feature = "input-trace")]
    keyboard_flush_pending: bool,
}

impl Trace {
    pub fn new(path: Option<PathBuf>, capacity: usize) -> io::Result<Self> {
        let mut buf = Vec::new();

        if path.is_some() {
            buf.try_reserve_exact(capacity).map_err(io::Error::other)?;
        }

        Ok(Self {
            buf: path.as_ref().map(|_| buf),
            path,
            lost: false,
            #[cfg(feature = "input-trace")]
            keyboard_flush_pending: false,
        })
    }

    /// Whether events are recorded; callers skip building costly events otherwise.
    pub fn enabled(&self) -> bool {
        self.buf.is_some()
    }

    #[cfg(feature = "input-trace")]
    pub fn keyboard_queued(&mut self, key: u32) {
        if self.enabled() {
            self.push(Event::Number("keyboard-queued", key.into()));
            self.keyboard_flush_pending = true;
        }
    }

    #[cfg(feature = "input-trace")]
    pub fn before_client_flush(&mut self) {
        if std::mem::take(&mut self.keyboard_flush_pending) {
            self.push(Event::Number("keyboard-flush", 1));
        }
    }

    pub fn push(&mut self, event: Event) {
        if let Some(buf) = &mut self.buf {
            if buf.len() < buf.capacity() {
                buf.push((stilra_sys::time::monotonic_ns(), event))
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
                    Event::Dmabuf(id, fmt, modifier, exporter, cpu) => writeln!(
                        out,
                        "{ns} dmabuf surface={id} fmt={} mod={modifier:#x} exporter={exporter} path={}",
                        std::str::from_utf8(fmt).unwrap(),
                        if *cpu { "cpu" } else { "gpu-needed" }
                    )?,
                    Event::Present(path) => {
                        use crate::render::direct::PresentPath::*;
                        writeln!(
                            out,
                            "{ns} present path={}",
                            match path {
                                Direct | DirectCopy => "direct",
                                Compose => "compose",
                            }
                        )?
                    }
                    Event::Planes(plan) => writeln!(out, "{ns} planes {plan}")?,
                    Event::OutputColor(n) => {
                        writeln!(out, "{ns} output-color hdr=on tf=pq white={n}")?
                    }
                    Event::HdrSurface(id, path) => {
                        writeln!(out, "{ns} hdr-surface id={id} path={path}")?
                    }
                    Event::Flip(enabled) => writeln!(
                        out,
                        "{ns} flip {}",
                        if *enabled { "async" } else { "vsync" }
                    )?,
                    Event::ColorRepresentation(change) => writeln!(out, "{ns} {change}")?,
                    Event::Color(change) => writeln!(out, "{ns} {change}")?,
                    Event::Capture(event) => writeln!(out, "{ns} {event}")?,
                    Event::Protocol(event) => writeln!(out, "{ns} {event}")?,
                    Event::Config(status) => writeln!(out, "{ns} config {status}")?,
                    Event::Float(id, on) => writeln!(out, "{ns} float {id}:{}", u8::from(*on))?,
                    Event::Key(k, p) => writeln!(out, "{ns} key_in {k}:{}", u8::from(*p))?,
                    Event::Action(name) => writeln!(out, "{ns} action {name}")?,
                    Event::Number(k, n) => writeln!(out, "{ns} {k} {n}")?,
                    Event::Text(text) => writeln!(out, "{ns} {text}")?,
                    Event::Animation(kind, id, started) => writeln!(
                        out,
                        "{ns} animation {kind}:{id}:{}",
                        if *started { "start" } else { "end" }
                    )?,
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
