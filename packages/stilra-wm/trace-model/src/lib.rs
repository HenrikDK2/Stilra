//! Compositor trace payloads: the types bound to the `wm-core-api` event vocabulary and
//! their text and profiler rendering.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

mod payload;
pub mod protocol;

pub use payload::{ColorChange, ContentKind, PresentPath, RepresentationChange, VulkanStages};

use protocol::ProtocolEvent;
use std::{
    fs::File,
    io::{self, BufWriter, Write},
};
use wm_capture::trace::CaptureEvent;

pub type Event = wm_core_api::trace::Event<Detail>;
pub type Trace = wm_core_api::trace::Trace<Detail>;

/// Compositor payload types carried by trace events.
pub enum Detail {}

impl wm_core_api::trace::Detail for Detail {
    type Present = PresentPath;
    type Planes = wm_kms_scanout::planes::Plan;
    type ColorRepresentation = RepresentationChange;
    type Color = ColorChange;
    type VulkanStages = VulkanStages;
    type Capture = CaptureEvent;
    type Protocol = ProtocolEvent;

    fn write(out: &mut BufWriter<File>, ns: u64, event: &Event) -> io::Result<()> {
        match event {
            Event::Present(path) => {
                use crate::PresentPath::*;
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

    #[inline]
    fn profile(event: &Event) -> Option<(&'static str, [u64; 4])> {
        match event {
            Event::Capture(CaptureEvent::Frame {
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
