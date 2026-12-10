//! Compositor trace: the event vocabulary and the recording sink.
//!
//! Every area of the compositor pushes into one [`Trace`]. Variants whose payload
//! is a compositor-specific type (present path, plane plan, colour changes, capture
//! and protocol events) take that type from a [`Detail`] implementation, so this
//! crate stays below the compositor while callers keep naming `Event::Present(..)`.

use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::PathBuf,
};

/// Compositor-specific payload types and their text and profiler rendering.
pub trait Detail: Sized {
    type Present;
    type Planes;
    type ColorRepresentation;
    type Color;
    type VulkanStages;
    type Capture;
    type Protocol;

    /// Write one event whose payload is a detail type; called only for those variants.
    fn write(out: &mut BufWriter<File>, ns: u64, event: &Event<Self>) -> io::Result<()>;

    /// Profiler instant for a detail event, if it has one.
    fn profile(event: &Event<Self>) -> Option<(&'static str, [u64; 4])>;
}

pub enum Event<D: Detail> {
    Dmabuf(u32, [u8; 4], u64, std::sync::Arc<str>, bool),
    HdrSurface(u32, &'static str),
    OutputColor(u16, &'static str),
    Flip(bool),
    Present(D::Present),
    Planes(D::Planes),
    ColorRepresentation(D::ColorRepresentation),
    Color(D::Color),
    Float(u32, bool),
    Key(u32, bool),
    Config(&'static str),
    Action(&'static str),
    Number(&'static str, u64),
    VulkanCompose(D::VulkanStages, usize),
    /// Animation kind, window id, started (true) or finished (false).
    Animation(&'static str, u32, bool),
    Capture(D::Capture),
    Text(Box<str>),
    Protocol(D::Protocol),
}

pub struct Trace<D: Detail> {
    events: stilra_trace::Trace<Event<D>>,
    #[cfg(feature = "input-trace")]
    keyboard_flush_pending: bool,
}

impl<D: Detail> Trace<D> {
    pub fn new(path: Option<PathBuf>, capacity: usize) -> io::Result<Self> {
        Ok(Self {
            events: stilra_trace::Trace::new(path, capacity)?,
            #[cfg(feature = "input-trace")]
            keyboard_flush_pending: false,
        })
    }

    /// Whether events are recorded; callers skip building costly events otherwise.
    pub fn enabled(&self) -> bool {
        self.events.enabled()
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

    pub fn push(&mut self, event: Event<D>) {
        stilra_trace::profile::observe(false, || profile_event(&event));
        self.events.push(event);
    }

    /// Record without a profiler instant: the caller already emits one.
    pub fn push_quiet(&mut self, event: Event<D>) {
        self.events.push(event);
    }

    // The corresponding key-dispatch span already records this in the profiler.
    pub fn key(&mut self, key: u32, down: bool) {
        self.events.push(Event::Key(key, down));
    }

    pub fn write(&self) -> io::Result<()> {
        self.events.write(|out, ns, event| match event {
            Event::Dmabuf(id, fmt, modifier, exporter, cpu) => writeln!(
                out,
                "{ns} dmabuf surface={id} fmt={} mod={modifier:#x} exporter={exporter} path={}",
                String::from_utf8_lossy(fmt),
                if *cpu { "cpu" } else { "gpu-needed" }
            ),
            Event::OutputColor(n, source) => {
                writeln!(
                    out,
                    "{ns} output-color hdr=on tf=pq white={n} source={source}"
                )
            }
            Event::HdrSurface(id, path) => {
                writeln!(out, "{ns} hdr-surface id={id} path={path}")
            }
            Event::Flip(enabled) => writeln!(
                out,
                "{ns} flip {}",
                if *enabled { "async" } else { "vsync" }
            ),
            Event::Config(status) => writeln!(out, "{ns} config {status}"),
            Event::Float(id, on) => writeln!(out, "{ns} float {id}:{}", u8::from(*on)),
            Event::Key(k, p) => writeln!(out, "{ns} key_in {k}:{}", u8::from(*p)),
            Event::Action(name) => writeln!(out, "{ns} action {name}"),
            Event::Number(k, n) => writeln!(out, "{ns} {k} {n}"),
            Event::Text(text) => writeln!(out, "{ns} {text}"),
            Event::Animation(kind, id, started) => writeln!(
                out,
                "{ns} animation {kind}:{id}:{}",
                if *started { "start" } else { "end" }
            ),
            Event::Present(_)
            | Event::Planes(_)
            | Event::ColorRepresentation(_)
            | Event::Color(_)
            | Event::VulkanCompose(..)
            | Event::Capture(_)
            | Event::Protocol(_) => D::write(out, ns, event),
        })
    }
}

fn profile_event<D: Detail>(event: &Event<D>) -> Option<(&'static str, [u64; 4])> {
    match event {
        Event::Number(name, value) => Some((name, [*value, 0, 0, 0])),
        Event::Key(key, down) => Some(("key_in", [u64::from(*key), u64::from(*down), 0, 0])),
        _ => D::profile(event),
    }
}
