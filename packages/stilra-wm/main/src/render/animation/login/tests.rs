//! Frame by frame through the login: what the greeter's compositor puts on screen as its
//! client ends, and what the desktop waits for.
use crate::render::animation::Settings;
use crate::state::State;
use crate::testing::{PassHarness, peer};
use std::{collections::BTreeMap, io::Write, os::fd::AsFd};
use stilra_wlclient::noop_core;
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer, wl_compositor::WlCompositor, wl_output::WlOutput, wl_shm,
        wl_shm_pool::WlShmPool, wl_surface::WlSurface,
    },
};
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager,
    ext_session_lock_surface_v1::{self as lock_surface, ExtSessionLockSurfaceV1 as LockSurface},
    ext_session_lock_v1::ExtSessionLockV1 as Lock,
};
use wayland_server::Display;
use wm_core::layout::Rect;

/// One monitor, small enough for the software renderer.
const SIZE: (i32, i32) = (96, 64);
/// The greeter's picture, as the XRGB8888 pixel on screen.
const PICTURE: [u8; 4] = [0x20, 0x80, 0xc0, 0xff];
const SECOND: u64 = 1_000_000_000;

#[derive(Default)]
struct Probe {
    globals: BTreeMap<String, u32>,
    configure: Option<(u32, u32, u32)>,
}

crate::testing::peer::record_globals!(Probe);

noop_core!(Probe: WlCompositor, WlSurface, WlOutput, wl_shm::WlShm, WlShmPool, WlBuffer, LockManager, Lock);

impl Dispatch<LockSurface, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &LockSurface,
        event: lock_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let lock_surface::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            probe.configure = Some((serial, width, height));
        }
    }
}

/// A compositor with the Vulkan renderer, one lock client and the picture that is on screen.
struct Rig {
    display: Display<State>,
    state: State,
    client: [Option<peer::Peer<Probe>>; 1],
    screen: Vec<u8>,
    poll: stilra_sys::event::Poll,
    lock: Option<Lock>,
}

impl Rig {
    /// `None` without a Vulkan device.
    fn new(greeter: bool) -> Option<Self> {
        let (harness, stream) = PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        state.outputs[0].set_native_size(SIZE);
        state.display_replaced(1, SIZE, 60_000);
        let size = (state.w, state.h);
        let renderer = crate::gpu::Selection::Vulkan.open("headless", size).ok()?;
        state.render.gpu = Some(crate::gpu::Renderer::new(renderer));
        state.session.greeter = greeter;
        let mut rig = Self {
            display,
            state,
            client: [Some(peer::Peer::new(stream))],
            screen: Vec::new(),
            poll: stilra_sys::event::Poll::new().unwrap(),
            lock: None,
        };
        rig.pump();
        Some(rig)
    }

    fn peer(&self) -> &peer::Peer<Probe> {
        self.client[0].as_ref().unwrap()
    }

    fn pump(&mut self) {
        peer::pump(&mut self.client, || {
            self.state.dispatch_clients(&mut self.display).unwrap();
            self.state.schedule_commits().unwrap();
            self.state.flush_client_events(&mut self.display).unwrap();
        });
    }

    /// One wakeup of the KMS loop: a new frame goes on screen unless nothing changed or
    /// the login holds the picture, as `Head::frame_gate` decides.
    fn wake(&mut self, now: u64) -> &[u8] {
        if self.state.login_hold(now).is_none() && !self.state.dirty.is_empty() {
            self.state.headless_compose(&self.poll).expect("compose");
            while self.state.gpu_busy() {
                assert_eq!(self.poll.wait().unwrap(), crate::gpu::COMPLETE);
                self.state.gpu_complete(&self.poll, 60).expect("complete");
            }
            self.screen = presented(&mut self.state);
        }
        &self.screen
    }

    fn lock(&mut self) {
        let client = self.peer();
        let q = &client.queue.handle();
        self.lock = Some(client.bind::<LockManager>(1).lock(q, ()));
        self.pump();
    }

    /// Covers the output with the greeter's picture.
    fn show_login_screen(&mut self) -> (WlSurface, LockSurface) {
        let client = self.peer();
        let q = &client.queue.handle();
        let surface = client.bind::<WlCompositor>(4).create_surface(q, ());
        let output = client.bind::<WlOutput>(1);
        let role = self
            .lock
            .as_ref()
            .unwrap()
            .get_lock_surface(&surface, &output, q, ());
        self.pump();

        let probe = &mut self.client[0].as_mut().unwrap().probe;
        let (serial, width, height) = probe.configure.take().expect("configured");
        role.ack_configure(serial);
        let buffer = self.buffer((width as i32, height as i32));
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, width as i32, height as i32);
        surface.commit();
        self.pump();

        (surface, role)
    }

    fn buffer(&self, (width, height): (i32, i32)) -> WlBuffer {
        let path = std::env::temp_dir().join(format!("wm-login-{}", std::process::id()));
        let mut file = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        file.write_all(&PICTURE.repeat((width * height) as usize))
            .unwrap();
        let client = self.peer();
        let q = &client.queue.handle();
        let shm = client.bind::<wl_shm::WlShm>(1);
        let pool = shm.create_pool(file.as_fd(), width * height * 4, q, ());
        let format = wl_shm::Format::Xrgb8888;

        pool.create_buffer(0, width, height, width * 4, format, q, ())
    }

    /// The greeter ends: its connection closes while its process still runs.
    fn disconnect(&mut self) {
        self.client[0].take().unwrap().disconnect();
        self.state.dispatch_clients(&mut self.display).unwrap();
    }
}

/// The frame the headless output shows: a lock surface alone is presented directly.
fn presented(state: &mut State) -> Vec<u8> {
    let Some(frame) = state.direct.presented.clone() else {
        let gpu = state.render.gpu.as_mut().unwrap();
        return gpu.core.canvas.dump().unwrap();
    };
    let row = SIZE.0 as usize * 4;
    let mut pixels = vec![0; row * SIZE.1 as usize];
    let source = frame.source().expect("a readable buffer");
    for (y, line) in pixels.chunks_exact_mut(row).enumerate() {
        assert!(source.copy_rows((0, y), line, row, row, 1));
    }
    pixels
}

fn filled(screen: &[u8], pixel: [u8; 4]) -> bool {
    screen.len() == (SIZE.0 * SIZE.1 * 4) as usize
        && screen.as_chunks::<4>().0.iter().all(|p| *p == pixel)
}

#[stilra_unit::test]
fn the_greeters_compositor_never_draws_over_its_last_frame() {
    let Some(mut rig) = Rig::new(true) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let plain = rig.state.desktop_pixel();
    assert!(filled(rig.wake(SECOND), plain), "drawn before any client");
    rig.lock();
    rig.show_login_screen();
    assert!(filled(rig.wake(2 * SECOND), PICTURE), "the login screen");

    rig.disconnect();

    // The handoff copies whatever is on screen once the process has ended too.
    for now in [3 * SECOND, 3 * SECOND + SECOND / 2] {
        assert!(filled(rig.wake(now), PICTURE), "a frame at {now} ns");
    }
    // The wait is bounded: a greeter that never ends leaves no login form up.
    assert!(filled(rig.wake(8 * SECOND), plain), "the wait ended");
}

#[stilra_unit::test]
fn a_login_screen_that_is_replaced_is_drawn_at_once() {
    let Some(mut rig) = Rig::new(true) else {
        return eprintln!("skipped: no Vulkan device");
    };
    rig.lock();
    let (surface, role) = rig.show_login_screen();
    assert!(filled(rig.wake(SECOND), PICTURE));
    role.destroy();
    surface.destroy();
    rig.pump();
    assert!(filled(rig.wake(2 * SECOND), PICTURE), "kept meanwhile");

    rig.show_login_screen();
    assert_eq!(rig.state.login_hold(2 * SECOND), None, "drawn again");
}

/// The lock of a user's session stays opaque over the desktop when its client dies.
#[stilra_unit::test]
fn a_users_session_draws_its_lock_without_waiting_for_a_lost_client() {
    let Some(mut rig) = Rig::new(false) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let plain = rig.state.desktop_pixel();
    rig.lock();
    rig.show_login_screen();
    assert!(filled(rig.wake(SECOND), PICTURE));

    rig.disconnect();

    assert!(filled(rig.wake(2 * SECOND), plain));
}

fn state() -> State {
    let (harness, _client) = PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.render.anim.settings = Settings::default();
    state.clock.presentation = true;
    state
}

/// A wallpaper surface covering `rect`, mapped.
fn map_wallpaper(scene: &mut crate::testing::scene::Scene, id: u32, rect: Rect) {
    let index = scene.surface(0, id);
    let surface = &mut scene.state.surfaces[index];
    surface.layer_shell.namespace = "wallpaper".into();
    surface.order.layer = -2;
    surface.mapped = true;
    surface.rect = Some(rect);
}

#[stilra_unit::test]
fn only_outputs_with_content_skip_the_black_reveal() {
    let mut state = state();
    state.begin_login(&[]);
    state.reveal_login();
    assert!(
        state.render.anim.scene_overlay(),
        "no content keeps the fade"
    );
    let mut state = self::state();
    let id = state.outputs[0].id;
    state.begin_login(&[id + 1]);
    state.reveal_login();
    let canvas = state.outputs[0].canvas;
    assert_eq!(
        state.render.anim.session_shades(canvas).next(),
        Some((canvas, stilra_color::Rgba::opaque(0, 0, 0))),
        "another output's content does not skip this one"
    );
    let mut state = self::state();
    state.begin_login(&[id]);
    state.reveal_login();
    assert!(!state.render.anim.scene_overlay());
}

#[stilra_unit::test]
fn the_first_present_waits_at_most_the_hold_for_a_wallpaper() {
    let mut state = state();
    assert_eq!(state.login_hold(0), None, "no content, no wait");
    let id = state.outputs[0].id;
    state.begin_login(&[id]);
    let until = state.render.anim.login.until.unwrap();
    let start = until - super::HOLD_NS;
    assert_eq!(state.login_hold(start), Some(until));
    assert_eq!(state.login_hold(until), None);
    assert_eq!(state.login_hold(start), None, "a passed hold never returns");
}

#[stilra_unit::test]
fn the_wait_ends_as_soon_as_the_wallpaper_is_there() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let id = scene.state.outputs[0].id;
    let canvas = scene.state.outputs[0].canvas;
    scene.state.begin_login(&[id]);
    let start = scene.state.render.anim.login.until.unwrap() - super::HOLD_NS;
    assert!(scene.state.login_hold(start).is_some(), "not there yet");
    map_wallpaper(&mut scene, 4, canvas);
    assert_eq!(scene.state.login_hold(start + 1), None);
}
