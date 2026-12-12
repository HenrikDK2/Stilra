use crate::{handlers::presentation::Frame, state::State, trace::Event};
use stilra_sys_display::drm::FlipEvent;
pub(super) use wm_kms::timing::{Timing, note_flip_event, timestamp};

pub(super) fn submit(state: &mut State) {
    state.dma_release.submit();
    state.submit_feedback();
    let overview = state.render.anim.overview.visible();
    let hidden = state.occluded_ids();
    let cursor = state
        .cursor
        .source
        .as_ref()
        .and_then(|source| source.surface.as_ref());

    for surface in &mut state.surfaces {
        let visible = surface.rect.is_some() && !hidden.contains(&surface.id);
        let pointer = cursor == Some(&surface.obj);
        surface.submitted_callbacks = if visible || overview && surface.mapped || pointer {
            surface.committed_callbacks
        } else {
            surface.vblank_callbacks
        };
    }

    state.occlusion.recycle(hidden);
}

pub(super) fn callbacks_only(state: &State) -> bool {
    !state.dma_release.pending()
        && !state.surfaces.iter().any(|surface| {
            surface.rect.is_some() && (surface.timing.ready || surface.ready_feedback())
        })
}

pub(super) fn submit_callback_vblank(state: &mut State) {
    let overview = state.render.anim.overview.visible();
    let hidden = state.occluded_ids();
    let cursor = state
        .cursor
        .source
        .as_ref()
        .and_then(|source| source.surface.as_ref());

    for surface in &mut state.surfaces {
        let pointer = cursor == Some(&surface.obj);

        if surface.rect.is_some() && !hidden.contains(&surface.id)
            || overview && surface.mapped
            || pointer
        {
            surface.vblank_callbacks = surface.committed_callbacks;
            surface.submitted_callbacks = surface.vblank_callbacks;
        }
    }

    state.occlusion.recycle(hidden);
}

pub(super) fn complete_callback_vblank(state: &mut State, event: &FlipEvent) {
    let ns = timestamp(event);
    state.trace.push(Event::Number("kms-vblank-ns", ns));
    state.signal_release_points();

    // The flip can complete first at the same refresh.
    let advance = event.sequence.wrapping_sub(state.presentation_seq as u32);

    if advance <= i32::MAX as u32 {
        state.presentation_seq += u64::from(advance);
    }

    for surface in &mut state.surfaces {
        let count = std::mem::take(&mut surface.vblank_callbacks);
        surface.submitted_callbacks -= count;
        send_callbacks(surface, count, ns);
    }
}

pub(super) fn cancel_callback_vblank(state: &mut State) {
    for surface in &mut state.surfaces {
        surface.submitted_callbacks -= std::mem::take(&mut surface.vblank_callbacks);
    }
}

pub(super) fn complete(state: &mut State, event: &FlipEvent, refresh_mhz: i32, asynchronous: bool) {
    let ns = timestamp(event);

    if event.page_flip {
        state.trace.push(Event::Number("present", event.user_data));
        state.trace.push(Event::Number("present_kernel_ns", ns));
        let period = state.outputs[0].refresh_period_ns();

        if let Some((elapsed, missed)) = super::frame_trace::complete(event.user_data, ns, period) {
            let now = stilra_sys::time::monotonic_ns();
            state.profile_capture.frame(now, elapsed, period, missed);
        }
    } else {
        state.trace.push(Event::Number("kms-vblank-ns", ns));
    }

    let frame = Frame::kms(
        ns,
        event.sequence,
        &mut state.presentation_seq,
        refresh_mhz,
        event.page_flip,
        asynchronous,
    );

    let _feedback =
        stilra_trace::profile::span!("presentation-feedback", [event.user_data, 0, 0, 0]);

    for surface in &mut state.surfaces {
        frame.complete(surface, &state.wl_outputs, &mut state.trace);
        let count = std::mem::take(&mut surface.submitted_callbacks);
        surface.vblank_callbacks = 0;
        send_callbacks(surface, count, ns);
    }
}

fn send_callbacks(surface: &mut crate::state::Surface, count: usize, ns: u64) {
    surface.committed_callbacks -= count;

    for callback in surface.callbacks.drain(..count) {
        callback.done((ns / 1_000_000) as u32);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::handlers::cursor_surface::Source;
    use crate::session::spawn::{PortalPeer, Programs};
    use crate::trace::Trace;
    use std::os::unix::net::UnixStream;
    use std::sync::Arc;
    use std::time::Duration;
    use wayland_client::{Connection, Dispatch, QueueHandle, protocol::*};
    use wayland_server::Display;

    struct Client {
        compositor: Option<wl_compositor::WlCompositor>,
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for Client {
        fn event(
            state: &mut Self,
            registry: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _: &(),
            _: &Connection,
            qh: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global {
                name,
                interface,
                version,
            } = event
                && interface == "wl_compositor"
            {
                state.compositor = Some(registry.bind(name, version.min(6), qh, ()));
            }
        }
    }

    wayland_client::delegate_noop!(Client: ignore wl_compositor::WlCompositor);
    wayland_client::delegate_noop!(Client: ignore wl_surface::WlSurface);
    wayland_client::delegate_noop!(Client: ignore wl_callback::WlCallback);

    pub(crate) fn cursor_state() -> (Display<State>, State, Connection, wl_surface::WlSurface) {
        let mut display: Display<State> = Display::new().unwrap();
        let handle = display.handle();
        crate::handlers::register(&handle, true, false).unwrap();
        let signals = stilra_sys::event::Signals::with_shutdown_deadline(Duration::from_secs(1));
        let programs = Programs::new(
            signals,
            String::new(),
            String::new(),
            "test".into(),
            None,
            1,
            Arc::new(PortalPeer),
        )
        .unwrap();
        let mut state =
            State::new(800, 600, programs, Trace::new(None, 64).unwrap(), 0, vec![]).unwrap();
        let (server_sock, client_sock) = UnixStream::pair().unwrap();
        handle
            .insert_client(server_sock, Arc::new(PortalPeer))
            .unwrap();

        let conn = Connection::from_socket(client_sock).unwrap();
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let mut client = Client { compositor: None };
        let _reg = conn.display().get_registry(&qh, ());
        let _ = conn.flush();
        display.dispatch_clients(&mut state).unwrap();
        display.flush_clients().unwrap();
        queue.roundtrip(&mut client).unwrap();

        let surface = client.compositor.as_ref().unwrap().create_surface(&qh, ());
        let _cb = surface.frame(&qh, ());
        surface.commit();
        let _ = conn.flush();
        display.dispatch_clients(&mut state).unwrap();

        let obj = state.surfaces[0].obj.clone();
        state.cursor.source = Some(Source {
            surface: Some(obj),
            hotspot: (0, 0),
        });
        assert_eq!(state.surfaces[0].committed_callbacks, 1);
        assert!(state.surfaces[0].rect.is_none());

        (display, state, conn, surface)
    }

    #[test]
    fn cursor_surface_callbacks_complete_on_kms_flip_and_vblank() {
        let event = FlipEvent {
            sequence: 1,
            tv_sec: 1,
            tv_usec: 0,
            user_data: 1,
            page_flip: true,
        };

        let (mut display, mut state, _conn, _surf) = cursor_state();
        submit(&mut state);
        assert_eq!(state.surfaces[0].submitted_callbacks, 1);
        complete(&mut state, &event, 60_000, false);
        display.flush_clients().unwrap();
        assert_eq!(state.surfaces[0].committed_callbacks, 0);
        assert!(state.surfaces[0].callbacks.is_empty());

        let (mut display, mut state, _conn, _surf) = cursor_state();
        submit_callback_vblank(&mut state);
        assert_eq!(state.surfaces[0].vblank_callbacks, 1);
        complete_callback_vblank(&mut state, &event);
        display.flush_clients().unwrap();
        assert_eq!(state.surfaces[0].committed_callbacks, 0);
        assert!(state.surfaces[0].callbacks.is_empty());
    }
}
