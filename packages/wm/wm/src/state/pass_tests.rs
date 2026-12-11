use super::State;
use crate::{handlers, spawn::PortalPeer, trace::Trace};
use std::{io, os::unix::net::UnixStream, sync::Arc, time::Duration};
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
use wayland_server::Display;
use wm_core::{config::Config, keymap::Mods};

#[derive(Default)]
pub(super) struct ClientData {
    compositor: Option<WlCompositor>,
    seat: Option<WlSeat>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    pointer: Option<WlPointer>,
    windows: Vec<(
        WlSurface,
        xdg_surface::XdgSurface,
        xdg_toplevel::XdgToplevel,
    )>,
    pub(super) motions: Vec<(u32, f64, f64)>,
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

pub(super) struct Harness {
    pub(super) display: Display<State>,
    pub(super) state: State,
    conn: Connection,
    queue: EventQueue<ClientData>,
    pub(super) client: ClientData,
    next_sync: u32,
}

impl Harness {
    pub(super) fn sync(&mut self) {
        self.next_sync += 1;
        let target = self.next_sync;
        self.conn.display().sync(&self.queue.handle(), target);

        for _ in 0..256 {
            let _ = self.conn.flush();
            self.display.dispatch_clients(&mut self.state).unwrap();
            let _ = self.display.flush_clients();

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
}

pub(super) fn setup_state(window_count: usize, inhibit_fullscreen: bool) -> Harness {
    let mut config = Config::parse("", Mods::SUPER).unwrap();
    config.animations.enabled = false;
    config.idle.inhibit_fullscreen = inhibit_fullscreen;
    let signals =
        stilra_sys::event::Signals::with_shutdown_deadline(Duration::from_secs(2)).unwrap();
    let programs = crate::spawn::Programs::new(
        signals,
        String::new(),
        String::new(),
        "wm-pass-test".into(),
        None,
        1,
        Arc::new(PortalPeer),
    )
    .unwrap();
    let display = Display::<State>::new().unwrap();
    let mut handle = display.handle();
    handlers::register(&handle, true, false).unwrap();

    let mut state = State::new(
        1920,
        1080,
        programs,
        Trace::new(None, 1 << 12).unwrap(),
        Mods::SUPER.xkb(),
        Config::parse("", Mods::SUPER).unwrap().layouts,
    )
    .unwrap();
    state.start_outputs(&handle, 120_000, 1, &config, "headless");
    state.set_time_scale(1);
    state.apply_startup_config(config, None).unwrap();

    let (server, client_stream) = UnixStream::pair().unwrap();
    client_stream.set_nonblocking(true).unwrap();
    let origin = crate::capture::policy::Origin::new(&server, &state.policy);
    handle.insert_client(server, Arc::new(origin)).unwrap();
    let conn = Connection::from_socket(client_stream).unwrap();
    let queue = conn.new_event_queue();
    conn.display().get_registry(&queue.handle(), ());

    let mut h = Harness {
        display,
        state,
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

    let ids: Vec<u32> = h
        .state
        .surfaces
        .iter()
        .filter(|s| s.top.is_some())
        .map(|s| s.id)
        .collect();
    assert_eq!(ids.len(), window_count);

    for (i, id) in ids.iter().copied().enumerate() {
        h.state.surfaces[i].mapped = true;
        h.state.model.insert_with_geometry(id, None, None);
    }

    h.state.arrange();
    let handle = h.display.handle();
    h.state.before_draw(&handle);
    assert!(!h.state.render.anim.active());
    State::flush_wayland(&mut h.display).unwrap();
    h.state.dirty.clear();
    h.sync();

    assert!(h.state.surfaces[0].rect.is_some());

    h
}

#[test]
#[ignore = "timing, run by hand"]
fn input_wake_pass_cost() {
    const EVENTS: u32 = 20_000;

    for (windows, inhibit_fullscreen) in [(8, false), (8, true), (100, false), (100, true)] {
        let mut h = setup_state(windows, inhibit_fullscreen);
        let handle = h.display.handle();
        let rect = h.state.surfaces[0].rect.unwrap();
        let x0 = f64::from(rect.x) + f64::from(rect.w) * 0.5;
        let y0 = f64::from(rect.y) + f64::from(rect.h) * 0.5;

        h.state.motion(1, x0, y0);
        h.state.before_draw(&handle);
        State::flush_wayland(&mut h.display).unwrap();

        let mut samples = Vec::with_capacity(5);

        for _ in 0..5 {
            let start = stilra_sys::scheduling::thread_cpu_ns();

            for step in 0..EVENTS {
                let dx = f64::from(step & 7) * 0.1;
                h.state.motion(1 + (step & 1), x0 + dx, y0);
                h.state.schedule_commits().unwrap();
                h.state.before_draw(&handle);
                std::hint::black_box(h.state.pending_callbacks());
                h.state.schedule_diagnostics();
                h.state.flush_capture();
                State::flush_wayland(&mut h.display).unwrap();
                h.state.settle_shm();
            }

            let spent = stilra_sys::scheduling::thread_cpu_ns() - start;
            samples.push(spent as f64 / f64::from(EVENTS) / 1e3);
        }

        samples.sort_by(f64::total_cmp);
        let label = format!("windows={windows} inhibit_fullscreen={inhibit_fullscreen}");
        println!(
            "input-wake pass: {label} -> median {:.3} us (best {:.3}, worst {:.3})",
            samples[2], samples[0], samples[4]
        );
    }
}
