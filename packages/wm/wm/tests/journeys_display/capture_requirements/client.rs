//! A private portal peer driven alongside the real compositor in one journey.

#[path = "events.rs"]
mod events;

use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};
use stilra_journey::{Control, Journey};
use stilra_share_protocol::client::{
    wm_share_pool_v1::WmSharePoolV1,
    wm_share_session_v1::{Reason, WmShareSessionV1},
    wm_share_source_v1::WmShareSourceV1,
    wm_share_v1::{CursorMode, SizeMode, WmShareV1},
};
use stilra_sys::{event::Poll, shared_mapping::SharedMapping};
use stilra_wlclient::Source;
use wayland_client::Connection;
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1, ext_session_lock_v1::ExtSessionLockV1,
};

pub struct Portal {
    source: Source<State>,
    poll: Poll,
    state: State,
    sync: u32,
}

#[derive(Default)]
struct State {
    manager: Option<WmShareV1>,
    lock_manager: Option<ExtSessionLockManagerV1>,
    streams: Vec<Stream>,
    synced: u32,
    locked: bool,
}

#[derive(Default)]
struct Stream {
    object: Option<WmShareSessionV1>,
    pool: Option<WmSharePoolV1>,
    serial: u32,
    max: (u32, u32),
    size: (u32, u32),
    allocated: bool,
    slots: BTreeMap<u32, Slot>,
    ready: VecDeque<Ready>,
    damage: bool,
    shown: u32,
    events: Vec<&'static str>,
}

struct Slot {
    map: SharedMapping,
    offset: usize,
    stride: usize,
}

struct Ready {
    slot: u32,
    crop: [u32; 4],
    pts: u64,
    seq: u32,
}

pub struct Frame {
    pub size: (u32, u32),
    pub crop: [u32; 4],
    pub pts: u64,
    pub seq: u32,
    pub pixels: Vec<u8>,
}

impl Frame {
    pub fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let at = ((y * self.size.0 + x) * 4) as usize;
        [self.pixels[at + 2], self.pixels[at + 1], self.pixels[at]]
    }

    pub fn solid(&self, rgb: [u8; 3]) {
        for y in 0..self.size.1 {
            for x in 0..self.size.0 {
                assert_eq!(self.rgb(x, y), rgb, "slot pixel ({x}, {y})");
            }
        }
    }
}

impl Portal {
    pub fn open(journey: &mut Journey) -> Self {
        let socket = journey.connect_portal();
        socket.set_nonblocking(true).expect("portal nonblocking");
        let connection = Connection::from_socket(socket).expect("portal connection");
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let poll = Poll::new().expect("portal poll");
        poll.watch(journey.wakeups(), 2)
            .expect("compositor wakeups");
        let mut source = Source::from_queue(connection, queue);
        source.watch(&poll, 1).expect("portal readiness");
        let mut portal = Self {
            source,
            poll,
            state: State::default(),
            sync: 0,
        };
        portal.until(journey, "portal globals", |state| state.manager.is_some());
        portal.settle(journey);
        portal
    }

    pub fn window(&self, id: u32) -> WmShareSourceV1 {
        self.state
            .manager
            .as_ref()
            .unwrap()
            .toplevel_source(id, &self.source.handle(), ())
    }

    pub fn output(&self) -> WmShareSourceV1 {
        self.state
            .manager
            .as_ref()
            .unwrap()
            .output_source("WM-1".into(), &self.source.handle(), ())
    }

    pub fn start(
        &mut self,
        journey: &mut Journey,
        source: &WmShareSourceV1,
        size: (u32, u32),
    ) -> usize {
        let index = self.state.streams.len();
        let qh = self.source.handle();
        let session = self.state.manager.as_ref().unwrap().create_session(
            source,
            CursorMode::Hidden,
            SizeMode::Fit,
            size.0,
            size.1,
            "capture-requirements".into(),
            "Capture requirements".into(),
            &qh,
            index,
        );
        self.state.streams.push(Stream {
            object: Some(session),
            ..Stream::default()
        });
        self.until(journey, "session constraints", |state| {
            state.streams[index].serial != 0
        });
        let stream = &mut self.state.streams[index];
        stream.pool = Some(stream.object.as_ref().unwrap().buffer_pool(
            stream.serial,
            2,
            u32::from_le_bytes(*b"XR24"),
            Vec::new(),
            1,
            stream.max.0,
            stream.max.1,
            &qh,
            index,
        ));
        self.until(journey, "the memfd slots", |state| {
            state.streams[index].allocated
        });
        index
    }

    pub fn session(&self, index: usize) -> &WmShareSessionV1 {
        self.state.streams[index].object.as_ref().unwrap()
    }

    pub fn private(&mut self, journey: &mut Journey, on: bool) {
        self.state
            .manager
            .as_ref()
            .unwrap()
            .set_private(u32::from(on));
        self.settle(journey);
    }

    pub fn lock(&mut self, journey: &mut Journey) -> ExtSessionLockV1 {
        let lock = self
            .state
            .lock_manager
            .as_ref()
            .expect("session lock manager")
            .lock(&self.source.handle(), ());
        self.until(journey, "session locked", |state| state.locked);
        lock
    }

    pub fn stop(&mut self, journey: &mut Journey, index: usize) {
        self.state.streams[index]
            .object
            .take()
            .unwrap()
            .stop(Reason::Client);
        self.settle(journey);
    }

    pub fn arm(&mut self, index: usize) {
        let stream = &self.state.streams[index];
        stream.object.as_ref().unwrap().refresh();
        stream.pool.as_ref().unwrap().capture(0);
    }

    pub fn capture(&mut self, journey: &mut Journey, index: usize) -> Frame {
        self.arm(index);
        self.receive(journey, index)
    }

    pub fn receive(&mut self, journey: &mut Journey, index: usize) -> Frame {
        self.until(journey, "a completed slot", |state| {
            !state.streams[index].ready.is_empty()
        });
        let stream = &mut self.state.streams[index];
        let ready = stream.ready.pop_front().unwrap();
        let slot = &stream.slots[&ready.slot];
        let width = stream.size.0 as usize * 4;
        let mut pixels = vec![0; width * stream.size.1 as usize];
        for (row, bytes) in pixels.chunks_exact_mut(width).enumerate() {
            slot.map
                .read(slot.offset + row * slot.stride, bytes)
                .expect("read completed slot");
        }
        Frame {
            size: stream.size,
            crop: ready.crop,
            pts: ready.pts,
            seq: ready.seq,
            pixels,
        }
    }

    pub fn assert_state_before_ready(&self, index: usize, shown: u32) {
        let stream = &self.state.streams[index];
        assert_eq!(stream.shown, shown);
        let state = stream
            .events
            .iter()
            .rposition(|event| *event == "state")
            .expect("state event");
        let ready = stream
            .events
            .iter()
            .rposition(|event| *event == "ready")
            .expect("ready event");
        assert!(state < ready, "the effective state precedes delivery");
    }

    pub fn settle(&mut self, journey: &mut Journey) {
        self.sync += 1;
        let sync = self.sync;
        self.source
            .connection()
            .display()
            .sync(&self.source.handle(), sync);
        self.until(journey, "portal round trip", |state| state.synced >= sync);
    }

    fn until(&mut self, journey: &mut Journey, what: &str, ready: impl Fn(&State) -> bool) {
        for _ in 0..2_000 {
            self.source
                .dispatch(&mut self.state)
                .expect("portal dispatch");
            if ready(&self.state) {
                return;
            }
            if !self.source.prepare(&self.poll).expect("portal flush") {
                continue;
            }
            journey.advance(Duration::ZERO);
            let token = self.poll.wait_timeout(8).expect("portal wait");
            self.source.ready(token.unwrap_or(0)).expect("portal read");
            if token.is_none() {
                journey.frames(1);
            }
        }
        panic!("timed out waiting for {what}");
    }
}
