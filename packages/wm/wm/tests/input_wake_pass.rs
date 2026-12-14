//! Per-wake `State` pass unit tests and microbenchmark.

use std::{
    io,
    ops::{Deref, DerefMut},
};

use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    backend::WaylandError,
    delegate_noop,
    protocol::{
        wl_callback::WlCallback, wl_compositor::WlCompositor, wl_pointer::WlPointer, wl_registry,
        wl_seat::WlSeat, wl_surface::WlSurface,
    },
};

use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wm::testing::PassHarness;
use wm_core::layout::Rect;

#[derive(Default)]
struct ClientData {
    compositor: Option<WlCompositor>,
    seat: Option<WlSeat>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    pointer: Option<WlPointer>,
    windows: Vec<(
        WlSurface,
        xdg_surface::XdgSurface,
        xdg_toplevel::XdgToplevel,
    )>,
    motions: Vec<(u32, f64, f64)>,
    synced: u32,
}

delegate_noop!(ClientData: ignore WlCompositor);
delegate_noop!(ClientData: ignore WlSurface);
delegate_noop!(ClientData: ignore WlSeat);
delegate_noop!(ClientData: ignore xdg_wm_base::XdgWmBase);
delegate_noop!(ClientData: ignore xdg_surface::XdgSurface);
delegate_noop!(ClientData: ignore xdg_toplevel::XdgToplevel);

impl Dispatch<WlPointer, ()> for ClientData {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wayland_client::protocol::wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wayland_client::protocol::wl_pointer::Event::Motion {
            time,
            surface_x,
            surface_y,
        } = event
        {
            state.motions.push((time, surface_x, surface_y));
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for ClientData {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };

        match interface.as_str() {
            "wl_compositor" => {
                state.compositor = Some(registry.bind(name, version.min(6), qh, ()));
            }
            "wl_seat" => {
                state.seat = Some(registry.bind(name, version.min(5), qh, ()));
            }
            "xdg_wm_base" => {
                state.wm_base = Some(registry.bind(name, version.min(6), qh, ()));
            }
            _ => {}
        }
    }
}

impl Dispatch<WlCallback, u32> for ClientData {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        sync: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.synced = state.synced.max(*sync);
    }
}

struct Harness {
    pass: PassHarness,
    conn: Connection,
    queue: EventQueue<ClientData>,
    client: ClientData,
    next_sync: u32,
}

impl Deref for Harness {
    type Target = PassHarness;

    fn deref(&self) -> &Self::Target {
        &self.pass
    }
}

impl DerefMut for Harness {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.pass
    }
}

impl Harness {
    fn new(window_count: usize, inhibit_fullscreen: bool) -> Self {
        let (pass, client_stream) = PassHarness::new(inhibit_fullscreen);
        let conn = Connection::from_socket(client_stream).unwrap();
        let queue = conn.new_event_queue();
        conn.display().get_registry(&queue.handle(), ());

        let mut h = Self {
            pass,
            conn,
            queue,
            client: ClientData::default(),
            next_sync: 0,
        };

        h.sync();

        let qh = h.queue.handle();
        let seat = h.client.seat.as_ref().expect("wl_seat bound");
        h.client.pointer = Some(seat.get_pointer(&qh, ()));
        let compositor = h.client.compositor.as_ref().expect("wl_compositor bound");
        let wm_base = h.client.wm_base.as_ref().expect("xdg_wm_base bound");

        for _ in 0..window_count {
            let surface = compositor.create_surface(&qh, ());
            let xdg = wm_base.get_xdg_surface(&surface, &qh, ());
            let toplevel = xdg.get_toplevel(&qh, ());
            h.client.windows.push((surface, xdg, toplevel));
        }

        h.sync();
        h.pass.map_toplevels(window_count);
        h.sync();
        assert!(h.pass.surface_rect(0).is_some());

        h
    }

    fn sync(&mut self) {
        self.next_sync += 1;
        let target = self.next_sync;
        self.conn.display().sync(&self.queue.handle(), target);

        for _ in 0..256 {
            let _ = self.conn.flush();
            self.pass.dispatch_and_flush();

            if let Some(guard) = self.queue.prepare_read() {
                match guard.read() {
                    Ok(_) => {}
                    Err(WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => panic!("client read: {e}"),
                }
            }

            self.queue.dispatch_pending(&mut self.client).unwrap();
            let _ = self.conn.flush();

            if self.client.synced >= target {
                return;
            }
        }

        panic!("client sync {target} did not complete");
    }

    fn last_motion(&self) -> Option<(u32, f64, f64)> {
        self.client.motions.last().copied()
    }
}

#[test]
fn pending_callbacks_tracks_unoccluded_and_occluded_surfaces() {
    let mut h = Harness::new(2, false);
    assert!(!h.pending_callbacks());

    h.set_committed_callbacks(0, 1);
    assert!(h.pending_callbacks());

    // Cover surface 0 completely with an opaque higher-stack surface 1.
    let cover = Rect::new(0, 0, 800, 600);
    h.set_opaque_surface(0, cover, 0);
    h.set_opaque_surface(1, cover, 1);

    h.clear_dirty();
    assert!(!h.pending_callbacks());
}

#[test]
fn pending_callbacks_tracks_partial_and_combined_covers_independently() {
    let mut h = Harness::new(4, false);
    h.set_opaque_surface(0, Rect::new(0, 0, 100, 50), 0);
    h.set_opaque_surface(1, Rect::new(0, 50, 100, 50), 0);
    h.set_opaque_surface(2, Rect::new(0, 0, 50, 100), 1);
    h.set_opaque_surface(3, Rect::new(50, 50, 50, 50), 1);
    h.set_committed_callbacks(0, 1);
    h.set_committed_callbacks(1, 1);
    h.clear_dirty();
    assert!(h.pending_callbacks());

    // Only the second image is completely covered. Reuse the cached result.
    h.set_committed_callbacks(0, 0);
    assert!(!h.pending_callbacks());

    // A one-pixel gap makes the second callback runnable again.
    h.set_opaque_surface(3, Rect::new(51, 50, 49, 50), 1);
    assert!(h.pending_callbacks());
}

#[test]
fn surface_at_respects_stack_and_last_wins_ties() {
    let mut h = Harness::new(2, false);
    let overlap = Rect::new(0, 0, 400, 400);
    let id0 = h.surface_id(0);
    let id1 = h.surface_id(1);

    h.set_opaque_surface(0, overlap, 0);
    h.set_opaque_surface(1, overlap, 0);

    // Equal stack keys: later surface in `surfaces` wins (matches max_by_key).
    assert_eq!(h.input_target_id((20.0, 20.0)), Some(id1));

    // Higher surface stack wins.
    h.set_surface_stack(0, 1, None);
    assert_eq!(h.input_target_id((20.0, 20.0)), Some(id0));

    // Equal stack: floating window higher in `model.stack()` wins.
    h.set_surface_stack(0, 0, Some(id0));
    h.set_surface_stack(1, 0, Some(id1));
    assert!(h.set_float(id1, true, overlap));
    assert!(h.set_float(id0, true, overlap));
    assert_eq!(h.input_target_id((20.0, 20.0)), Some(id0));
}

#[test]
fn deliver_hovered_motion_coalesces_in_place_and_flushes_latest() {
    let mut h = Harness::new(1, false);
    let br = h.surface_buffer_rect(0);
    let (x, y) = (f64::from(br.x + 10), f64::from(br.y + 10));

    h.motion(10, x, y);
    h.motion(11, x + 5.0, y);
    h.motion(12, x + 15.0, y);
    h.motion(13, x + 25.0, y);

    h.flush_motion();
    h.flush_wayland();
    h.sync();

    let last = h.last_motion().expect("pointer motion delivered");
    assert_eq!(last.0, 13);
    assert!((last.1 - 35.0).abs() < 1e-3);
    assert!((last.2 - 10.0).abs() < 1e-3);
}

#[test]
fn before_draw_handles_inhibit_fullscreen_transitions() {
    let mut h = Harness::new(1, true);
    let id = h.surface_id(0);

    h.before_draw();
    assert!(!h.idle_was_inhibited());

    h.set_fullscreen(id, true);
    h.arrange();
    h.before_draw();
    assert!(h.idle_was_inhibited());

    h.set_fullscreen(id, false);
    h.arrange();
    h.before_draw();
    assert!(!h.idle_was_inhibited());
}

#[test]
#[ignore = "timing, run by hand"]
fn input_wake_pass_cost() {
    const EVENTS: u32 = 20_000;

    for (windows, inhibit_fullscreen) in [(8, false), (8, true), (100, false), (100, true)] {
        let mut h = Harness::new(windows, inhibit_fullscreen);
        let rect = h.surface_rect(0).unwrap();
        let x0 = f64::from(rect.x) + f64::from(rect.w) * 0.5;
        let y0 = f64::from(rect.y) + f64::from(rect.h) * 0.5;

        h.motion(1, x0, y0);
        h.before_draw();
        h.flush_wayland();

        let mut samples = Vec::with_capacity(5);

        for _ in 0..5 {
            samples.push(h.measure_wake_pass_us(EVENTS, x0, y0));
        }

        samples.sort_by(f64::total_cmp);
        let label = format!("windows={windows} inhibit_fullscreen={inhibit_fullscreen}");
        println!(
            "input-wake pass: {label} -> median {:.3} us (best {:.3}, worst {:.3})",
            samples[2], samples[0], samples[4]
        );
    }
}

#[test]
#[ignore = "timing, run by hand"]
fn covered_callback_wake_cost() {
    for windows in [8, 100, 1000] {
        let mut h = Harness::new(windows, false);
        let queries = if windows < 1000 { 20_000 } else { 2_000 };

        for (waiters, exposed) in [
            (0, false),
            (1, false),
            (windows - 1, false),
            (windows - 1, true),
        ] {
            h.overlap_callback_waiters(waiters, exposed);
            let mut samples: [f64; 5] =
                std::array::from_fn(|_| h.measure_pending_callbacks_us(queries));
            samples.sort_by(f64::total_cmp);
            println!(
                "callback queries: windows={windows} waiters={waiters} exposed={exposed} us={samples:?}"
            );
        }
    }
}
