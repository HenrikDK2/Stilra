//! A compositor with the Vulkan renderer and one lock client, woken as the KMS
//! loop wakes a monitor. Without a Vulkan device its tests are skipped, unless
//! a driver was chosen: then they fail.

use super::super::held_by_login;
use crate::backend::kms::pacing::Pace;
use crate::commit::timing::TimingStateOps as _;
use crate::output::output_size::display_replaced;
use crate::render::animation::login::report::LoginReportState as _;
use crate::state::State;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::state::pass::PassState as _;
use crate::testing::PassHarness;
use crate::testing::peer;
use std::collections::BTreeMap;
use std::io::Write;
use std::os::fd::AsFd;
use stilra_sys::event::Poll;
use stilra_sys::event::Timer;
use stilra_wlclient::noop_core;
use wayland_client::Connection;
use wayland_client::Dispatch;
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_shm;
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_surface_v1::ExtSessionLockSurfaceV1 as LockSurface;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_surface_v1::{
    self as lock_surface,
};
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_v1::ExtSessionLockV1 as Lock;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1 as LayerShell;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::Anchor;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1 as LayerSurface;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    self as layer_surface,
};
use wayland_server::Display;
use wm_commit_model::direct::Pixel;

/// One monitor, small enough for the software renderer and whole at scale 1.15.
pub(super) const SIZE: (i32, i32) = (92, 69);
/// The greeter's picture, as the XRGB8888 pixel on screen.
pub(super) const PICTURE: [u8; 4] = [0x20, 0x80, 0xc0, 0xff];
pub(super) const SECOND: u64 = 1_000_000_000;
/// The scale 1.15 in 1/120 steps.
pub(super) const FRACTIONAL: u32 = 138;

#[derive(Default)]
struct Probe {
    globals: BTreeMap<String, u32>,
    configure: Option<(u32, u32, u32)>,
}

crate::testing::peer::record_globals!(Probe);

noop_core!(Probe: WlCompositor, WlSurface, WlOutput, wl_shm::WlShm, WlShmPool, WlBuffer, LockManager, Lock, LayerShell);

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

impl Dispatch<LayerSurface, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &LayerSurface,
        event: layer_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let layer_surface::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            probe.configure = Some((serial, width, height));
        }
    }
}

/// A compositor with the Vulkan renderer, one lock client, one monitor's repaint
/// timer and the picture that is on screen.
pub(super) struct Rig {
    display: Display<State>,
    pub(super) state: State,
    client: [Option<peer::Peer<Probe>>; 1],
    pub(super) pace: Pace,
    poll: Poll,
    screen: Vec<u8>,
    lock: Option<Lock>,
    scale: u32,
    /// Off, the compositor draws as it did before it held for the greeter.
    pub(super) hold: bool,
}

impl Rig {
    pub(super) fn new(greeter: bool) -> Option<Self> {
        Self::scaled(greeter, 120)
    }

    pub(super) fn scaled(greeter: bool, scale: u32) -> Option<Self> {
        let (harness, stream) = PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        state.outputs[0].scale = wm_output::scale::Scale::from_120(scale);
        display_replaced(&mut state, 1, SIZE, 60_000);
        let renderer = vulkan((state.w, state.h))?;
        state.render.gpu = Some(crate::gpu::Renderer::new(renderer));
        state.session.greeter = greeter;
        let poll = Poll::new().unwrap();
        let pace = Pace::new(Default::default(), Timer::registered(&poll, 7).unwrap());
        let mut rig = Self {
            display,
            state,
            client: [Some(peer::Peer::new(stream))],
            pace,
            poll: Poll::new().unwrap(),
            screen: Vec::new(),
            lock: None,
            scale,
            hold: true,
        };
        rig.pump();
        Some(rig)
    }

    fn peer(&self) -> &peer::Peer<Probe> {
        self.client[0].as_ref().unwrap()
    }

    pub(super) fn pump(&mut self) {
        peer::pump(&mut self.client, || {
            self.state.dispatch_clients(&mut self.display).unwrap();
            self.state.schedule_commits().unwrap();
            self.state.before_draw(&self.display.handle());
            self.state.flush_client_events(&mut self.display).unwrap();
        });
    }

    /// One wakeup of the KMS loop: a new frame goes on screen unless nothing
    /// changed or the login gate holds the picture.
    pub(super) fn wake(&mut self, now: u64) -> Vec<u8> {
        let held = self.hold && held_by_login(&mut self.state, &mut self.pace, now).unwrap();

        if !held && !self.state.dirty.is_empty() {
            self.state.headless_compose(&self.poll).expect("compose");
            while self.state.gpu_busy() {
                assert_eq!(self.poll.wait().unwrap(), crate::gpu::COMPLETE);
                self.state.gpu_complete(&self.poll, 60).expect("complete");
            }
            self.screen = presented(&mut self.state);
            let output = self.state.outputs[0].id;
            self.state.login_frame_composed(output, now);
        }

        self.screen.clone()
    }

    pub(super) fn lock(&mut self) {
        let client = self.peer();
        let q = &client.queue.handle();
        self.lock = Some(client.bind::<LockManager>(1).lock(q, ()));
        self.pump();
    }

    /// Covers the newest output with the greeter's picture, at buffer scale 2 on
    /// a fractional one, as the greeter draws it.
    pub(super) fn show_login_screen(&mut self) -> (WlSurface, LockSurface) {
        let client = self.peer();
        let q = &client.queue.handle();
        let surface = client.bind::<WlCompositor>(4).create_surface(q, ());
        let output = client.bind::<WlOutput>(1);
        let lock = self.lock.as_ref().unwrap();
        let role = lock.get_lock_surface(&surface, &output, q, ());
        self.pump();

        let probe = &mut self.client[0].as_mut().unwrap().probe;
        let (serial, width, height) = probe.configure.take().expect("configured");
        role.ack_configure(serial);
        let factor = if self.scale == 120 { 1 } else { 2 };
        let size = (width as i32 * factor, height as i32 * factor);
        let buffer = self.buffer(size);
        surface.set_buffer_scale(factor);
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, size.0, size.1);
        surface.commit();
        self.pump();

        (surface, role)
    }

    fn buffer(&self, (width, height): (i32, i32)) -> WlBuffer {
        let name = format!("wm-login-{:?}", std::thread::current().id());
        let path = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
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

    /// Maps a wallpaper as a client does, from its first commit to its buffer.
    pub(super) fn show_wallpaper(&mut self) {
        let client = self.peer();
        let q = &client.queue.handle();
        let surface = client.bind::<WlCompositor>(4).create_surface(q, ());
        let shell = client.bind::<LayerShell>(1);
        let namespace = "wallpaper".into();
        let role = shell.get_layer_surface(&surface, None, Layer::Background, namespace, q, ());
        role.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        surface.commit();
        self.pump();

        let probe = &mut self.client[0].as_mut().unwrap().probe;
        let (serial, width, height) = probe.configure.take().expect("configured");
        role.ack_configure(serial);
        let size = (width as i32, height as i32);
        surface.attach(Some(&self.buffer(size)), 0, 0);
        surface.commit();
        self.pump();
    }

    /// The greeter ends: its connection closes while its process still runs.
    pub(super) fn disconnect(&mut self) {
        self.client[0].take().unwrap().disconnect();
        self.state.dispatch_clients(&mut self.display).unwrap();
    }
}

fn vulkan(size: (i32, i32)) -> Option<wm_gpu::Renderer<stilra_sys_vulkan::vk::Canvas>> {
    let chosen = ["VK_DRIVER_FILES", "VK_ICD_FILENAMES"]
        .iter()
        .any(|key| std::env::var_os(key).is_some());

    match crate::gpu::Selection::Software.open("headless", size) {
        Ok(renderer) => Some(renderer),
        Err(error) => {
            assert!(!chosen, "the chosen Vulkan driver opens no device: {error}");
            eprintln!("skipped: no Vulkan device");
            None
        }
    }
}

/// The frame the headless output shows: a lock surface alone is presented directly.
fn presented(state: &mut State) -> Vec<u8> {
    if let Some(frame) = state.direct.presented.clone() {
        let row = SIZE.0 as usize * 4;
        let mut pixels = vec![0; row * SIZE.1 as usize];
        let source = frame.source().expect("a readable buffer");
        for (y, line) in pixels.chunks_exact_mut(row).enumerate() {
            assert!(source.copy_rows(Pixel { x: 0, y }, line, row, row, 1));
        }
        return pixels;
    }

    let hdr = state.render.output_color.is_some();
    let canvas = &mut state.render.gpu.as_mut().unwrap().core.canvas;
    if hdr {
        canvas.dump_codes().unwrap().expect("a PQ frame")
    } else {
        canvas.dump().unwrap()
    }
}

pub(super) fn filled(screen: &[u8], pixel: [u8; 4]) -> bool {
    screen.len() == (SIZE.0 * SIZE.1 * 4) as usize
        && screen.as_chunks::<4>().0.iter().all(|p| *p == pixel)
}
