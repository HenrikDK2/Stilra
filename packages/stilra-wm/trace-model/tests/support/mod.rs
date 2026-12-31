//! One frame's worth of compositor events, shared by the allocation test and the bench.

use wm_capture::trace::CaptureEvent;
use wm_trace_model::{ContentKind, Event, PresentPath, Trace, VulkanStages, protocol};

pub fn push(trace: &mut Trace, sequence: u64) {
    trace.push(Event::Number("frame", sequence));
    trace.push(Event::Present(PresentPath::Direct));
    trace.push(Event::VulkanCompose(
        VulkanStages {
            upload: sequence,
            blur: 1,
            draw: 2,
            submit: 3,
            fence_export: 4,
            wait: 5,
        },
        3,
    ));
    trace.push(Event::Protocol(protocol::ProtocolEvent::ContentType {
        surface: sequence as u32,
        kind: ContentKind::Video,
    }));
    trace.push(Event::Capture(CaptureEvent::Frame {
        id: 1,
        seq: sequence,
        rects: 2,
        width: 3,
        height: 4,
        copy_ns: 5,
        worker_ns: 6,
    }));
}
