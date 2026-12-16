pub(crate) use wm_capture::trace::*;

pub(super) fn profile_ready(stream: &super::stream::Stream, pts: u64) {
    stilra_trace::profile::mark(false, || {
        use wayland_server::Resource;

        (
            "service:capture-ready",
            [
                u64::from(stream.id),
                u64::from(stream.object.id().protocol_id()),
                u64::from(stream.seq),
                pts,
            ],
        )
    });
}
