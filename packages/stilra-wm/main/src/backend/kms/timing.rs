use crate::{handlers::presentation::Frame, state::State, trace::Event};
use stilra_sys_display::drm::FlipEvent;
pub(super) use wm_kms::timing::{Timing, note_flip_event, timestamp};

pub(super) fn submit(state: &mut State) {
    submit_with(state, false);
}

/// A composed frame was queued: its content is latched, so with `early-frame-callbacks`
/// the visible surfaces get `done` now instead of at the flip. Only the frame that
/// carries the commits may do this; cursor-plane and vblank-only submits use `submit`.
pub(super) fn submit_composed(state: &mut State) {
    // opt-switch: owner=lead since=2026-12-16
    let early = stilra_sys::opt!("early-frame-callbacks");
    if early {
        stilra_sys::opt_active!("early-frame-callbacks");
    }
    submit_with(state, early);
}

fn submit_with(state: &mut State, early: bool) {
    let now = stilra_sys::time::monotonic_ns();
    let seq = state.clock.seq;
    state.sync.release.submit();
    state.submit_feedback();

    if early {
        state.flush_motion_with_callbacks(|surface| surface.committed_callbacks);
    }

    let overview = state.render.anim.overview.visible();
    let hidden = state.occluded_ids();
    let cursor = state.pointer.cursor.surface();

    for surface in &mut state.surfaces {
        let pointer = cursor == Some(&surface.obj);
        if !surface.callback_visible(&hidden, overview, pointer) {
            surface.submitted_callbacks = surface.vblank_callbacks;
        } else if early {
            // Everything committed so far was composed into this frame. Later
            // commits wait for the next one; the flip then finds nothing to resend.
            let count = surface.committed_callbacks;
            if count > 0 {
                let _callbacks =
                    stilra_trace::profile::span!("kms-frame-callbacks", [seq, 0, 0, 0]);
                send_callbacks(surface, count, now);
            }
            surface.vblank_callbacks = 0;
            surface.submitted_callbacks = 0;
        } else {
            surface.submitted_callbacks = surface.committed_callbacks;
        }
    }

    state.callbacks.occlusion.recycle(hidden);
}

pub(super) fn callbacks_only(state: &State) -> bool {
    !state.sync.release.pending()
        && !state.surfaces.iter().any(|surface| {
            surface.rect.is_some() && (surface.timing.ready || surface.ready_feedback())
        })
}

pub(super) fn submit_callback_vblank(state: &mut State) {
    let overview = state.render.anim.overview.visible();
    let hidden = state.occluded_ids();
    let cursor = state.pointer.cursor.surface();

    for surface in &mut state.surfaces {
        let pointer = cursor == Some(&surface.obj);

        if surface.callback_visible(&hidden, overview, pointer) {
            surface.vblank_callbacks = surface.committed_callbacks;
            surface.submitted_callbacks = surface.vblank_callbacks;
        }
    }

    state.callbacks.occlusion.recycle(hidden);
}

pub(super) fn complete_callback_vblank(state: &mut State, event: &FlipEvent) {
    let ns = timestamp(event);
    state.trace.push(Event::Number("kms-vblank-ns", ns));
    state.signal_release_points();

    // The flip can complete first at the same refresh.
    let advance = event
        .sequence
        .wrapping_sub(state.clock.presentation_seq as u32);

    if advance <= i32::MAX as u32 {
        state.clock.presentation_seq += u64::from(advance);
    }

    state.flush_motion_with_callbacks(|surface| surface.vblank_callbacks);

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
        state.render.anim.session_presented(event.user_data);
        state.lock_frame_shown(event.user_data);
        state.trace.push(Event::Number("present", event.user_data));
        state.trace.push(Event::Number("present_kernel_ns", ns));
        let period = state.outputs[0].refresh_period_ns();

        if let Some((elapsed, missed)) = super::frame_trace::complete(event.user_data, ns, period) {
            let now = stilra_sys::time::monotonic_ns();
            state
                .diagnostics
                .capture
                .frame(now, elapsed, period, missed);
        }
    } else {
        state.trace.push(Event::Number("kms-vblank-ns", ns));
    }

    let frame = Frame::kms(
        ns,
        event.sequence,
        &mut state.clock.presentation_seq,
        refresh_mhz,
        event.page_flip,
        asynchronous,
    );

    let _feedback =
        stilra_trace::profile::span!("presentation-feedback", [event.user_data, 0, 0, 0]);

    state.flush_motion_with_callbacks(|surface| surface.submitted_callbacks);

    for surface in &mut state.surfaces {
        frame.complete(surface, &state.displays.wl, &mut state.trace);
        let count = std::mem::take(&mut surface.submitted_callbacks);
        surface.vblank_callbacks = 0;
        if count > 0 {
            let _callbacks =
                stilra_trace::profile::span!("kms-frame-callbacks", [event.user_data, 0, 0, 0]);
            send_callbacks(surface, count, ns);
        }
    }
}

fn send_callbacks(surface: &mut crate::state::Surface, count: usize, ns: u64) {
    surface.committed_callbacks -= count;

    for callback in surface.callbacks.drain(..count) {
        callback.done((ns / 1_000_000) as u32);
    }
}

#[cfg(feature = "unit-tests")]
pub(crate) mod tests {
    use super::*;
    use crate::handlers::cursor_surface::Source;
    use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, protocol::*};
    use wayland_server::Display;

    #[derive(Default)]
    struct Client {
        compositor: Option<wl_compositor::WlCompositor>,
        completed: Vec<usize>,
    }

    pub(crate) struct CursorClient {
        queue: EventQueue<Client>,
        client: Client,
    }

    impl CursorClient {
        pub(crate) fn assert_done(&mut self, display: &mut Display<State>, expected: &[usize]) {
            display.flush_clients().unwrap();
            self.receive();
            assert_eq!(self.client.completed, expected);
        }

        // Both socket ends live on this thread. A roundtrip would wait for a
        // server that cannot dispatch the sync request until the wait ends.
        fn receive(&mut self) {
            crate::testing::wayland::dispatch_available(&mut self.queue, &mut self.client)
                .unwrap_or_else(|error| panic!("read cursor events: {error}"));
        }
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
    impl Dispatch<wl_callback::WlCallback, usize> for Client {
        fn event(
            state: &mut Self,
            _: &wl_callback::WlCallback,
            _: wl_callback::Event,
            id: &usize,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            state.completed.push(*id);
        }
    }

    pub(crate) fn cursor_state() -> (Display<State>, State, CursorClient) {
        let (harness, client_sock) = crate::testing::PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let conn = Connection::from_socket(client_sock).unwrap();
        let queue = conn.new_event_queue();
        let qh = queue.handle();
        let mut client = CursorClient {
            queue,
            client: Client::default(),
        };

        let _registry = conn.display().get_registry(&qh, ());
        conn.flush().unwrap();
        display.dispatch_clients(&mut state).unwrap();
        display.flush_clients().unwrap();
        client.receive();

        let compositor = client.client.compositor.as_ref().unwrap();

        // Only the first role-less surface is the current pointer image.
        // An unrelated role-less surface must stay throttled.
        for id in 0_usize..2 {
            let surface = compositor.create_surface(&qh, ());
            let _callback = surface.frame(&qh, id);
            surface.commit();
        }

        conn.flush().unwrap();
        display.dispatch_clients(&mut state).unwrap();

        let obj = state.surfaces[0].obj.clone();
        state.pointer.cursor.source = Some(Source {
            surface: Some(obj),
            hotspot: (0, 0),
        });
        assert_eq!(state.surfaces.len(), 2);

        for surface in &state.surfaces {
            assert_eq!(surface.committed_callbacks, 1);
            assert!(surface.rect.is_none());
        }

        (display, state, client)
    }

    /// Queues frame `seq` and lands its flip.
    pub(crate) fn present(state: &mut State, seq: u32) {
        let event = FlipEvent {
            sequence: seq,
            seconds: 1,
            microseconds: 0,
            crtc: 0,
            user_data: seq.into(),
            page_flip: true,
        };

        submit_composed(state);
        complete(state, &event, 120_000, false);
    }

    #[stilra_unit::test]
    fn cursor_surface_callbacks_complete_on_kms_flip_and_vblank() {
        let event = FlipEvent {
            sequence: 1,
            seconds: 1,
            microseconds: 0,
            crtc: 0,
            user_data: 1,
            page_flip: true,
        };

        let (mut display, mut state, mut client) = cursor_state();
        submit(&mut state);
        assert_eq!(state.surfaces[0].submitted_callbacks, 1);
        assert_eq!(state.surfaces[1].submitted_callbacks, 0);
        complete(&mut state, &event, 60_000, false);
        assert_eq!(state.surfaces[0].committed_callbacks, 0);
        assert!(state.surfaces[0].callbacks.is_empty());
        assert_eq!(state.surfaces[1].committed_callbacks, 1);
        client.assert_done(&mut display, &[0]);

        let (mut display, mut state, mut client) = cursor_state();
        let event = FlipEvent {
            page_flip: false,
            ..event
        };

        submit_callback_vblank(&mut state);
        assert_eq!(state.surfaces[0].vblank_callbacks, 1);
        assert_eq!(state.surfaces[1].vblank_callbacks, 0);
        complete_callback_vblank(&mut state, &event);
        assert_eq!(state.surfaces[0].committed_callbacks, 0);
        assert!(state.surfaces[0].callbacks.is_empty());
        assert_eq!(state.surfaces[1].committed_callbacks, 1);
        client.assert_done(&mut display, &[0]);
    }
}

#[cfg(feature = "unit-tests")]
mod early_tests;

#[cfg(feature = "unit-tests")]
mod lock_tests;
