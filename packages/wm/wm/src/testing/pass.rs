//! Headless Wayland state harness (without Vulkan) for testing and benchmarking
//! per-wake `State` pass costs.

use crate::{State, handlers, spawn::PortalPeer, trace::Trace};
use std::{os::unix::net::UnixStream, sync::Arc, time::Duration};
use wayland_server::Display;
use wm_core::{config::Config, keymap::Mods, layout::Rect};

#[cfg(test)]
mod activation;
#[cfg(test)]
mod input;
#[cfg(test)]
mod pointer;
#[cfg(test)]
pub(crate) mod session_lock;
#[cfg(test)]
pub(crate) mod subsurface;

pub struct PassHarness {
    display: Display<State>,
    state: State,
}

impl PassHarness {
    pub fn new(inhibit_fullscreen: bool) -> (Self, UnixStream) {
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

        (Self { display, state }, client_stream)
    }

    #[cfg(test)]
    pub(crate) fn into_parts(self) -> (Display<State>, State) {
        (self.display, self.state)
    }

    pub fn dispatch_and_flush(&mut self) {
        self.state
            .batch_motion(|state| self.display.dispatch_clients(state))
            .unwrap();
        self.state.flush_client_events(&mut self.display).unwrap();
    }

    pub fn map_toplevels(&mut self, window_count: usize) {
        let ids: Vec<u32> = self
            .state
            .surfaces
            .iter()
            .filter(|s| s.top.is_some())
            .map(|s| s.id)
            .collect();
        assert_eq!(ids.len(), window_count);

        for (i, id) in ids.iter().copied().enumerate() {
            self.state.surfaces[i].mapped = true;
            self.state.model.insert_with_geometry(id, None, None);
        }

        self.state.arrange();
        let handle = self.display.handle();
        self.state.before_draw(&handle);
        assert!(!self.state.render.anim.active());
        self.state.flush_client_events(&mut self.display).unwrap();
        self.state.dirty.clear();
    }

    pub fn surface_id(&self, index: usize) -> u32 {
        self.state.surfaces[index].id
    }

    pub fn surface_rect(&self, index: usize) -> Option<Rect> {
        self.state.surfaces[index].rect
    }

    pub fn surface_buffer_rect(&self, index: usize) -> Rect {
        self.state.surfaces[index].buffer_rect()
    }

    pub fn set_committed_callbacks(&mut self, index: usize, count: usize) {
        self.state.surfaces[index].committed_callbacks = count;
    }

    pub fn set_opaque_surface(&mut self, index: usize, rect: Rect, stack: i8) {
        let s = &mut self.state.surfaces[index];
        s.rect = Some(rect);
        s.image_w = rect.w;
        s.image_h = rect.h;
        s.alpha = false;
        s.border = false;
        s.stack = stack;
        s.stack_root = None;
    }

    pub fn set_surface_stack(&mut self, index: usize, stack: i8, stack_root: Option<u32>) {
        let s = &mut self.state.surfaces[index];
        s.stack = stack;
        s.stack_root = stack_root;
    }

    pub fn clear_dirty(&mut self) {
        self.state.dirty.clear();
    }

    pub fn pending_callbacks(&self) -> bool {
        self.state.pending_callbacks()
    }

    /// Covered callback waiters under one opaque window, with an optional one-pixel gap.
    pub fn overlap_callback_waiters(&mut self, waiters: usize, exposed: bool) {
        let last = self.state.surfaces.len() - 1;
        assert!(waiters <= last);

        for index in 0..=last {
            let cover = index == last;
            let width = if cover && exposed { 799 } else { 800 };
            self.set_opaque_surface(index, Rect::new(0, 0, width, 600), i8::from(cover));
            self.set_committed_callbacks(
                index,
                usize::from((last - waiters..last).contains(&index)),
            );
        }

        self.clear_dirty();
        assert_eq!(self.pending_callbacks(), exposed && waiters != 0);
    }

    /// Warmed demand-query cost, without constructing a renderer or sending callbacks.
    pub fn measure_pending_callbacks_us(&self, queries: u32) -> f64 {
        let start = stilra_sys::scheduling::thread_cpu_ns();

        for _ in 0..queries {
            std::hint::black_box(self.state.pending_callbacks());
        }

        let spent = stilra_sys::scheduling::thread_cpu_ns() - start;
        spent as f64 / f64::from(queries) / 1e3
    }

    pub fn input_target_id(&self, point: (f64, f64)) -> Option<u32> {
        self.state.input_target(point).map(|s| s.id)
    }

    pub fn set_float(&mut self, id: u32, floating: bool, rect: Rect) -> bool {
        self.state.model.set_float(id, floating, rect)
    }

    pub fn set_fullscreen(&mut self, id: u32, fullscreen: bool) {
        self.state.model.set_fullscreen(id, fullscreen);
    }

    pub fn arrange(&mut self) {
        self.state.arrange();
    }

    pub fn motion(&mut self, time: u32, x: f64, y: f64) {
        self.state.motion(time, x, y);
    }

    pub fn flush_motion(&mut self) {
        self.state.flush_motion();
    }

    pub fn flush_wayland(&mut self) {
        self.state.flush_client_events(&mut self.display).unwrap();
    }

    pub fn before_draw(&mut self) {
        let handle = self.display.handle();
        self.state.before_draw(&handle);
    }

    pub fn idle_was_inhibited(&self) -> bool {
        self.state.idle_was_inhibited()
    }

    pub fn measure_wake_pass_us(&mut self, events: u32, x0: f64, y0: f64) -> f64 {
        let handle = self.display.handle();
        let start = stilra_sys::scheduling::thread_cpu_ns();

        for step in 0..events {
            let dx = f64::from(step & 7) * 0.1;
            self.state.motion(1 + (step & 1), x0 + dx, y0);
            self.state.schedule_commits().unwrap();
            self.state.before_draw(&handle);
            std::hint::black_box(self.state.pending_callbacks());
            self.state.schedule_diagnostics();
            self.state.flush_capture();
            self.state.flush_client_events(&mut self.display).unwrap();
            self.state.settle_shm();
        }

        let spent = stilra_sys::scheduling::thread_cpu_ns() - start;

        spent as f64 / f64::from(events) / 1e3
    }
}

#[cfg(test)]
#[test]
fn key_and_button_reach_the_client_before_composition_in_wire_order() {
    use super::Client;
    use wayland_server::protocol::wl_pointer::ButtonState;

    let (mut harness, socket) = PassHarness::new(false);
    let mut client = Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    client.dispatch().unwrap();
    client.listen_for_input();
    client.create_window("frame-input", 0x123456);
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    harness.map_toplevels(1);
    client.dispatch().unwrap();

    let (mut display, mut state) = harness.into_parts();
    state.motion(1, 960.0, 540.0);
    state.flush_client_events(&mut display).unwrap();
    client.dispatch().unwrap();
    state.dirty.add(state.bounds());
    let serial = state.serial;
    state.key(2, 30, true);
    state.pointer_button(3, 0x110, ButtonState::Pressed);
    state.before_draw(&display.handle());
    client.dispatch().unwrap();
    assert!(client.take_input().is_empty());

    // Observe the socket at the point a slow render starts, without waiting on a timer.
    let input = state.pending_input(serial, &mut display);
    state.flush_before_compose(input).unwrap();
    client.dispatch().unwrap();
    assert_eq!(client.take_input(), [(30, true), (0x110, true)]);

    state.pointer_button(4, 0x110, ButtonState::Released);
    state.key(5, 30, false);
    state.flush_client_events(&mut display).unwrap();
    client.dispatch().unwrap();
    assert_eq!(client.take_input(), [(0x110, false), (30, false)]);
}

#[cfg(test)]
#[test]
fn sync_stays_batched_without_damage_or_a_new_serial() {
    let (harness, socket) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = super::Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    state.flush_client_events(&mut display).unwrap();
    client.dispatch().unwrap();

    for damaged in [false, true] {
        let sync = client.sync();
        client.dispatch().unwrap();
        display.dispatch_clients(&mut state).unwrap();
        let serial = state.serial;
        if damaged {
            state.dirty.add(state.bounds());
        } else {
            state.dirty.clear();
            state.key(1, 30, true);
        }
        let input = state.pending_input(serial, &mut display);
        state.flush_before_compose(input).unwrap();
        client.dispatch().unwrap();
        assert!(!client.synced(sync));
        state.flush_client_events(&mut display).unwrap();
        client.dispatch().unwrap();
        assert!(client.synced(sync));
    }
}
