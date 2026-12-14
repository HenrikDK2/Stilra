//! Private portal connection with real resources, rings and capture worker jobs.

use super::events::{Probe, SIDE};
use crate::{
    capture::pace::{Delivery, deliver},
    state::{PixelStorage, State},
};
use std::{os::unix::net::UnixStream, sync::Arc};
use stilra_share_protocol::client::{
    wm_share_session_v1::WmShareSessionV1,
    wm_share_source_v1::WmShareSourceV1,
    wm_share_v1::{CursorMode, Memory, SizeMode, UltrawidePart, WmShareV1},
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy,
    backend::WaylandError,
    delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_registry::WlRegistry, wl_surface::WlSurface},
};
use wayland_protocols::{
    ext::session_lock::v1::client::{
        ext_session_lock_manager_v1::ExtSessionLockManagerV1, ext_session_lock_v1::ExtSessionLockV1,
    },
    xdg::shell::client::{
        xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel, xdg_wm_base::XdgWmBase,
    },
};
use wayland_server::Display;
use wm_core::layout::Rect;

delegate_noop!(Probe: ignore WmShareV1);
delegate_noop!(Probe: ignore WmShareSourceV1);
delegate_noop!(Probe: ignore WlCompositor);
delegate_noop!(Probe: ignore WlSurface);
delegate_noop!(Probe: ignore XdgWmBase);
delegate_noop!(Probe: ignore XdgSurface);
delegate_noop!(Probe: ignore XdgToplevel);
delegate_noop!(Probe: ignore ExtSessionLockManagerV1);
delegate_noop!(Probe: ignore ExtSessionLockV1);

#[derive(Clone, Copy, Debug)]
pub(super) enum Source {
    Output,
    Region,
    Ultrawide,
    Toplevel,
    Switchable,
    Thumbnail,
    Still,
}

impl Source {
    pub(super) const ALL: [Self; 7] = [
        Self::Output,
        Self::Region,
        Self::Ultrawide,
        Self::Toplevel,
        Self::Switchable,
        Self::Thumbnail,
        Self::Still,
    ];
}

pub(super) struct Opened {
    pub(super) manager: WmShareV1,
    pub(super) session: WmShareSessionV1,
}

pub(super) struct Harness {
    display: Display<State>,
    state: State,
    client: Connection,
    queue: EventQueue<Probe>,
    registry: WlRegistry,
    probe: Probe,
}

impl Harness {
    pub(super) fn new() -> Self {
        let (harness, _ordinary) = crate::testing::PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        state.outputs[0].canvas = Rect::new(0, 0, SIDE as i32, SIDE as i32);
        state.frame = PixelStorage::new(SIDE * SIDE * 4);
        let (server, socket) = UnixStream::pair().unwrap();
        socket.set_nonblocking(true).unwrap();
        display
            .handle()
            .insert_client(server, Arc::new(crate::spawn::PortalPeer))
            .unwrap();
        let client = Connection::from_socket(socket).unwrap();
        let queue = client.new_event_queue();
        let registry = client.display().get_registry(&queue.handle(), ());
        let mut harness = Self {
            display,
            state,
            client,
            queue,
            registry,
            probe: Probe::default(),
        };
        harness.pump();
        harness
    }

    fn bind<P: Proxy + 'static>(&self) -> P
    where
        Probe: Dispatch<P, ()>,
    {
        self.registry.bind(
            self.probe.globals[P::interface().name],
            1,
            &self.queue.handle(),
            (),
        )
    }

    pub(super) fn pump(&mut self) {
        self.client.flush().unwrap();
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.display.flush_clients().unwrap();
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("dispatch failed: {error}"),
            }
        }
        self.queue.dispatch_pending(&mut self.probe).unwrap();
    }

    fn window(&mut self) -> u32 {
        let q = self.queue.handle();
        let surface = self.bind::<WlCompositor>().create_surface(&q, ());
        let xdg = self.bind::<XdgWmBase>().get_xdg_surface(&surface, &q, ());
        let _top = xdg.get_toplevel(&q, ());
        self.pump();
        let surface = &mut self.state.surfaces[0];
        surface.mapped = true;
        surface.rect = Some(Rect::new(0, 0, SIDE as i32, SIDE as i32));
        surface.image_w = SIDE as i32;
        surface.image_h = SIDE as i32;
        surface.id
    }

    fn source(&mut self, manager: &WmShareV1, source: Source) -> WmShareSourceV1 {
        let q = self.queue.handle();
        let output = self.state.outputs[0].name.clone();
        match source {
            Source::Output => manager.output_source(output, &q, ()),
            Source::Ultrawide => manager.ultrawide_source(output, UltrawidePart::Center, &q, ()),
            Source::Toplevel => manager.toplevel_source(self.window(), &q, ()),
            _ => {
                let region =
                    manager.region_source(output, 0, 0, SIDE as u32, SIDE as u32, 0, &q, ());
                match source {
                    Source::Switchable => manager.switchable_source(&region, &q, ()),
                    Source::Thumbnail => {
                        manager.thumbnail_source(&region, SIDE as u32, SIDE as u32, &q, ())
                    }
                    Source::Still => manager.still_source(&region, &q, ()),
                    _ => region,
                }
            }
        }
    }

    pub(super) fn open(&mut self, source: Source) -> Opened {
        let manager = self.bind::<WmShareV1>();
        let source = self.source(&manager, source);
        let session = manager.create_session(
            &source,
            CursorMode::Hidden,
            SizeMode::Fit,
            SIDE as u32,
            SIDE as u32,
            String::new(),
            String::new(),
            &self.queue.handle(),
            (),
        );
        self.pump();
        assert_eq!(self.state.capture.streams.len(), 1);
        let pool = session.buffer_pool(
            self.probe.serial,
            2,
            u32::from_le_bytes(*b"XR24"),
            Vec::new(),
            Memory::Memfd as u32,
            SIDE as u32,
            SIDE as u32,
            &self.queue.handle(),
            (),
        );
        self.pump();
        self.wait_worker(|state| state.capture.streams[0].ring.is_none());
        pool.capture(0);
        self.pump();
        Opened { manager, session }
    }

    pub(super) fn start_copy(&mut self, pixel: [u8; 4], pts: u64) {
        for target in self.state.frame.as_chunks_mut::<4>().0 {
            target.copy_from_slice(&pixel);
        }
        let delivery = Delivery {
            frame: &self.state.frame,
            window_pixels: None,
            offset: 0,
            pq: None,
            stride: SIDE * 4,
            pointer: None,
            locked: self.state.session_lock.locked(),
            mask: [0; 4],
            exclusion: None,
            composed_ns: pts,
            jobs: &mut self.state.capture.jobs,
            poll: &self.state.dma_poll,
        };
        // A zero inline budget makes even the small fixture use the real worker.
        deliver(
            &mut self.state.capture.streams[0],
            delivery,
            &mut 0,
            &self.state.trace,
        )
        .unwrap();
        assert!(self.state.capture.streams[0].copying.is_some());
    }

    fn wait_worker(&mut self, pending: fn(&State) -> bool) {
        for _ in 0..10 {
            self.state.capture_jobs_ready();
            if !pending(&self.state) {
                self.pump();
                return;
            }
            assert!(
                self.state.dma_poll.wait_timeout(1000).unwrap().is_some(),
                "capture worker timed out"
            );
        }
        panic!("capture worker did not complete");
    }

    pub(super) fn finish_copy(&mut self) {
        self.wait_worker(|state| state.capture.streams[0].copying.is_some());
    }

    pub(super) fn assert_suppressed(&self) {
        assert!(self.probe.ready.is_empty(), "stale pixels announced ready");
        let stream = &self.state.capture.streams[0];
        assert_eq!(stream.seq, 0);
        let ring = stream.ring.as_ref().unwrap();
        assert_eq!(ring.oldest_armed(), Some(0));
        assert!(ring.has_fresh_damage());
    }

    pub(super) fn assert_frame(&self, pixel: [u8; 4], pts: u64) {
        assert_eq!(self.probe.ready.len(), 1);
        let ready = &self.probe.ready[0];
        assert_eq!((ready.seq, ready.pts), (1, pts));
        assert_eq!(ready.pixels, pixel.repeat(SIDE * SIDE));
    }

    pub(super) fn lock(&mut self) -> ExtSessionLockV1 {
        let object = self
            .bind::<ExtSessionLockManagerV1>()
            .lock(&self.queue.handle(), ());
        self.pump();
        assert!(self.state.session_lock.locked());
        object
    }
}
