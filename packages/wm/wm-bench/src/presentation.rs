use crate::surface::Surface;
use std::os::fd::{AsFd, OwnedFd};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, protocol::wl_surface::WlSurface};
use wayland_protocols::wp::presentation_time::client::{wp_presentation, wp_presentation_feedback};

pub(crate) struct Presentation {
    manager: wp_presentation::WpPresentation,
    render_fence: Option<OwnedFd>,
    callback: Option<u64>,
    frame: Option<(u64, u64, bool)>,
}

impl Presentation {
    pub(crate) fn new(manager: wp_presentation::WpPresentation) -> Self {
        Self {
            manager,
            render_fence: None,
            callback: None,
            frame: None,
        }
    }

    pub(crate) fn request(
        &mut self,
        surface: &WlSurface,
        queue: &QueueHandle<Surface>,
        fence: Option<OwnedFd>,
    ) {
        assert!(
            self.render_fence.is_none(),
            "game already has a frame pending"
        );
        self.render_fence = Some(fence.expect("game frame has a render fence"));
        self.manager.feedback(surface, queue, ());
    }

    pub(crate) fn callback(&mut self) {
        self.callback = Some(stilra_sys::time::monotonic_ns());
        self.report();
    }

    fn report(&mut self) {
        if let (Some(callback), Some((stamp, sequence, direct))) = (self.callback, self.frame) {
            self.callback = None;
            self.frame = None;
            let fence = self.render_fence.take().expect("requested feedback");
            let done = stilra_sys_vulkan::vk::fence_signal_ns(fence.as_fd()).unwrap_or(0);
            println!(
                "callback {callback} {stamp} {sequence} {} {done}\nshown",
                u8::from(direct)
            );
        }
    }
}

impl Dispatch<wp_presentation::WpPresentation, ()> for Surface {
    fn event(
        _: &mut Self,
        _: &wp_presentation::WpPresentation,
        event: wp_presentation::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation::Event::ClockId { clk_id } = event {
            assert_eq!(clk_id, 1, "presentation clock differs from injection clock");
        }
    }
}

impl Dispatch<wp_presentation_feedback::WpPresentationFeedback, ()> for Surface {
    fn event(
        state: &mut Self,
        _: &wp_presentation_feedback::WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wp_presentation_feedback::{Event, Kind};

        match event {
            Event::Presented {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
                seq_hi,
                seq_lo,
                flags,
                ..
            } => {
                let seconds = (u64::from(tv_sec_hi) << 32) | u64::from(tv_sec_lo);
                let stamp = seconds * 1_000_000_000 + u64::from(tv_nsec);
                let sequence = (u64::from(seq_hi) << 32) | u64::from(seq_lo);
                let direct = matches!(flags, WEnum::Value(flags) if flags.contains(Kind::ZeroCopy));
                let feedback = state.presentation.as_mut().expect("requested feedback");
                feedback.frame = Some((stamp, sequence, direct));
                feedback.report();
            }
            Event::Discarded => panic!("game frame discarded"),
            _ => {}
        }
    }
}
