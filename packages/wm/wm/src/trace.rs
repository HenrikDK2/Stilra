use std::{
    io::{self, Write},
    path::PathBuf,
};

use wayland_server::Resource;

pub enum Event {
    Dmabuf(u32, [u8; 4], u64, std::sync::Arc<str>, bool),
    HdrSurface(u32, &'static str),
    OutputColor(u16, &'static str),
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
    VulkanCompose(crate::diagnostics::VulkanStages, usize),
    /// Animation kind, window id, started (true) or finished (false).
    Animation(&'static str, u32, bool),
    Capture(crate::capture::CaptureEvent),
    Text(Box<str>),
    Protocol(crate::handlers::protocol_trace::ProtocolEvent),
}

pub struct Trace {
    events: stilra_trace::Trace<Event>,
    #[cfg(feature = "input-trace")]
    keyboard_flush_pending: bool,
}

impl Trace {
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

    pub fn push(&mut self, event: Event) {
        stilra_trace::profile::observe(false, || profile_event(&event));
        self.events.push(event);
    }

    // The corresponding key-dispatch span already records this in the profiler.
    pub(crate) fn key(&mut self, key: u32, down: bool) {
        self.events.push(Event::Key(key, down));
    }

    pub fn write(&self) -> io::Result<()> {
        self.events.write(|out, ns, event| match event {
            Event::Dmabuf(id, fmt, modifier, exporter, cpu) => writeln!(
                out,
                "{ns} dmabuf surface={id} fmt={} mod={modifier:#x} exporter={exporter} path={}",
                std::str::from_utf8(fmt).unwrap(),
                if *cpu { "cpu" } else { "gpu-needed" }
            ),
            Event::Present(path) => {
                use crate::render::direct::PresentPath::*;
                writeln!(
                    out,
                    "{ns} present path={}",
                    match path {
                        Direct | DirectCopy => "direct",
                        Compose => "compose",
                    }
                )
            }
            Event::Planes(plan) => writeln!(out, "{ns} planes {plan}"),
            Event::OutputColor(n, source) => {
                writeln!(out, "{ns} output-color hdr=on tf=pq white={n} source={source}")
            }
            Event::HdrSurface(id, path) => {
                writeln!(out, "{ns} hdr-surface id={id} path={path}")
            }
            Event::Flip(enabled) => writeln!(
                out,
                "{ns} flip {}",
                if *enabled { "async" } else { "vsync" }
            ),
            Event::ColorRepresentation(change) => writeln!(out, "{ns} {change}"),
            Event::Color(change) => writeln!(out, "{ns} {change}"),
            Event::Capture(event) => writeln!(out, "{ns} {event}"),
            Event::Protocol(event) => writeln!(out, "{ns} {event}"),
            Event::Config(status) => writeln!(out, "{ns} config {status}"),
            Event::Float(id, on) => writeln!(out, "{ns} float {id}:{}", u8::from(*on)),
            Event::Key(k, p) => writeln!(out, "{ns} key_in {k}:{}", u8::from(*p)),
            Event::Action(name) => writeln!(out, "{ns} action {name}"),
            Event::Number(k, n) => writeln!(out, "{ns} {k} {n}"),
            Event::VulkanCompose(stage, rects) => writeln!(
                out,
                "{ns} gpu-compose-stages upload_ns={} blur_ns={} draw_ns={} submit_ns={} fence_export_ns={} wait_ns={} blur_rects={rects}",
                stage.upload,
                stage.blur,
                stage.draw,
                stage.submit,
                stage.fence_export,
                stage.wait,
            ),
            Event::Text(text) => writeln!(out, "{ns} {text}"),
            Event::Animation(kind, id, started) => writeln!(
                out,
                "{ns} animation {kind}:{id}:{}",
                if *started { "start" } else { "end" }
            ),
        })
    }
}

fn profile_event(event: &Event) -> Option<(&'static str, [u64; 4])> {
    match event {
        Event::Number(name, value) => Some((name, [*value, 0, 0, 0])),
        Event::Key(key, down) => Some(("key_in", [u64::from(*key), u64::from(*down), 0, 0])),
        Event::Capture(crate::capture::CaptureEvent::Frame {
            id,
            seq,
            copy_ns,
            worker_ns,
            ..
        }) => Some((
            "capture-frame",
            [u64::from(*id), *seq, *copy_ns, *worker_ns],
        )),
        _ => None,
    }
}

impl crate::State {
    pub(crate) fn trace_frame(&mut self, output: Option<u32>, sequence: u64, awaits_flip: bool) {
        if stilra_trace::profile::enabled() {
            if output.is_none() && !awaits_flip {
                stilra_trace::profile::instant!("headless-composited", [sequence, 0, 0, 0]);
            }

            for head in self
                .outputs
                .iter()
                .filter(|head| output.is_none_or(|id| id == head.id))
            {
                for surface in self
                    .surfaces
                    .iter()
                    .filter(|surface| surface.entered & crate::state::output_bit(head.id) != 0)
                {
                    stilra_trace::profile::instant!(
                        "frame-surface",
                        [
                            sequence,
                            u64::from(head.id),
                            u64::from(surface.id),
                            surface.commit_generation,
                        ]
                    );

                    stilra_trace::profile::observe(false, || {
                        let client = surface.obj.client()?;
                        let origin = client.get_data::<crate::capture::policy::Origin>()?;
                        Some((
                            "surface-owner",
                            [
                                u64::from(surface.id),
                                origin.pid.map_or(0, u64::from),
                                origin.process_start_ticks.unwrap_or(u64::MAX),
                                0,
                            ],
                        ))
                    });
                }

                stilra_trace::profile::instant!(
                    "output-frame",
                    [
                        sequence,
                        u64::from(head.id),
                        head.refresh_period_ns(),
                        u64::from(awaits_flip),
                    ]
                );
            }
        }

        self.trace.events.push(Event::Number("frame", sequence));
    }
}
