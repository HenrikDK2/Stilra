use super::*;
use crate::render::direct::DirectPresent;
use std::sync::Mutex;
use stilra_wlclient::ShmPool;
use wayland_protocols::wp::presentation_time::client::{wp_presentation, wp_presentation_feedback};

pub(super) type Presentation = wp_presentation::WpPresentation;

events!(wl_callback::WlCallback, u64, |s, _o, _e, seq, _q| {
    s.host.displayed = s.presented.clone();
    s.host.paced = false;
    s.finish_dma_release();
    s.callbacks(None);

    if *seq != 0 {
        s.trace.push(Event::Number("present", *seq))
    }
});

pub(super) fn profile_feedback(
    state: &State,
    surface: &wl_surface::WlSurface,
    queue: &QueueHandle<State>,
    frame: u64,
) -> bool {
    if stilra_trace::profile::enabled()
        && frame != 0
        && state.host.profile_clock == Some(1)
        && let Some(presentation) = &state.host.profile_presentation
    {
        presentation.feedback(surface, queue, frame);
        return true;
    }

    false
}

events!(
    wp_presentation::WpPresentation,
    (),
    |state, _object, event, _data, _queue| {
        if let wp_presentation::Event::ClockId { clk_id } = event {
            state.host.profile_clock = Some(clk_id);
        }
    }
);

fn observe_presentation(event: wp_presentation_feedback::Event, frame: u64) {
    use wp_presentation_feedback::Event;

    match event {
        Event::Presented {
            tv_sec_hi,
            tv_sec_lo,
            tv_nsec,
            seq_hi,
            seq_lo,
            ..
        } => {
            let seconds = (u64::from(tv_sec_hi) << 32) | u64::from(tv_sec_lo);
            let sequence = (u64::from(seq_hi) << 32) | u64::from(seq_lo);
            let presented = seconds
                .saturating_mul(1_000_000_000)
                .saturating_add(u64::from(tv_nsec));
            stilra_trace::profile::instant!("nested-presented", [frame, presented, sequence, 0]);
        }
        Event::Discarded => stilra_trace::profile::instant!("nested-discarded", [frame, 0, 0, 0]),
        _ => {}
    }
}

impl Dispatch<wp_presentation_feedback::WpPresentationFeedback, u64> for State {
    fn event(
        _: &mut Self,
        _: &wp_presentation_feedback::WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        frame: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        observe_presentation(event, *frame);
    }
}

pub(super) fn damage_host_buffer(surface: &wl_surface::WlSurface, rect: wm_core::layout::Rect) {
    if surface.version() >= 4 {
        surface.damage_buffer(rect.x, rect.y, rect.w, rect.h);
    }
}

fn pool_size(buffer: &crate::handlers::Buffer) -> usize {
    buffer.offset + (buffer.h as usize - 1) * buffer.stride + buffer.w as usize * 4
}

pub(super) fn present_path(buffer: &crate::handlers::Buffer) -> crate::render::direct::PresentPath {
    use crate::render::direct::PresentPath;
    use std::sync::atomic::Ordering;

    if buffer.host_shareable.load(Ordering::Relaxed) {
        return PresentPath::Direct;
    }

    if !buffer.ten_bit && stilra_sys::memory::shareable_pool(&buffer.file, pool_size(buffer)) {
        buffer.host_shareable.store(true, Ordering::Relaxed);
        PresentPath::Direct
    } else {
        PresentPath::Compose
    }
}

/// Every buffer composes into the frame: the software cursor needs it.
pub(super) fn compose_only(_: &crate::handlers::Buffer) -> crate::render::direct::PresentPath {
    crate::render::direct::PresentPath::Compose
}

pub(super) fn shared_buffer(
    shm: &wl_shm::WlShm,
    queue: &QueueHandle<State>,
    frame: &DirectPresent,
) -> wl_buffer::WlBuffer {
    let buffer = frame.shm();
    let pool = ShmPool::from_file(shm, queue, &buffer.file, pool_size(buffer) as i32);
    pool.buffer(
        buffer.offset as i32,
        (buffer.w, buffer.h),
        buffer.stride as i32,
        wl_shm::Format::Xrgb8888,
        Mutex::new(Some(frame.clone())),
    )
}

impl Dispatch<wl_buffer::WlBuffer, Mutex<Option<DirectPresent>>> for State {
    fn event(
        _: &mut Self,
        obj: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        data: &Mutex<Option<DirectPresent>>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        obj.destroy();
        data.lock().unwrap().take();
    }
}
