//! Compositor trace. Event vocabulary and sink live in `wm_core::trace`; this file
//! binds the compositor payload types and keeps the State-reading frame instants.

use std::{
    fs::File,
    io::{self, BufWriter, Write},
};

use wayland_server::Resource;

pub type Event = wm_core::trace::Event<Detail>;
pub type Trace = wm_core::trace::Trace<Detail>;

/// Compositor payload types carried by trace events.
pub(crate) enum Detail {}

impl wm_core::trace::Detail for Detail {
    type Present = crate::render::direct::PresentPath;
    type Planes = crate::render::planes::Plan;
    type ColorRepresentation = crate::handlers::color_representation::RepresentationChange;
    type Color = crate::handlers::color_management::ColorChange;
    type VulkanStages = crate::diagnostics::VulkanStages;
    type Capture = crate::capture::CaptureEvent;
    type Protocol = crate::handlers::protocol_trace::ProtocolEvent;

    fn write(out: &mut BufWriter<File>, ns: u64, event: &Event) -> io::Result<()> {
        match event {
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
            Event::ColorRepresentation(change) => writeln!(out, "{ns} {change}"),
            Event::Color(change) => writeln!(out, "{ns} {change}"),
            Event::Capture(event) => writeln!(out, "{ns} {event}"),
            Event::Protocol(event) => writeln!(out, "{ns} {event}"),
            Event::VulkanCompose(stage, rects) => writeln!(
                out,
                "{ns} gpu-compose-stages upload_ns={} blur_ns={} draw_ns={} submit_ns={} fence_export_ns={} wait_ns={} blur_rects={rects}",
                stage.upload, stage.blur, stage.draw, stage.submit, stage.fence_export, stage.wait,
            ),
            _ => Ok(()),
        }
    }

    fn profile(event: &Event) -> Option<(&'static str, [u64; 4])> {
        match event {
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

        self.trace.push_quiet(Event::Number("frame", sequence));
    }
}
