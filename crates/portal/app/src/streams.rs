//! Seam between ScreenCast Start and PipeWire node production (slice S10).
//!
//! Start replies only once `StreamEvent::Started` carries the node's bound
//! global id and `object.serial`. Until S10 ships, `Unavailable` fails every
//! start (Start response 2). `WM_TEST_PORTAL_STREAMS=1` answers every start at
//! once with fake nodes `100 + ticket`, serial `1000 + ticket`, for flows.
use crate::grants::source::{Selection, Source};

pub struct StreamRequest {
    /// Session ticket; one stream set per session.
    pub ticket: u64,
    pub app_id: String,
    pub selection: Selection,
    /// Exactly one ScreenCast cursor mode bit.
    pub cursor_mode: u32,
}

/// One entry of the Start `streams` result.
#[derive(Clone, Debug)]
pub struct StreamInfo {
    pub node_id: u32,
    pub serial: u64,
    pub position: (i32, i32),
    pub size: (i32, i32),
    pub source_type: u32,
}

pub enum StreamEvent {
    Started {
        ticket: u64,
        streams: Vec<StreamInfo>,
    },
    Failed {
        ticket: u64,
    },
    /// A started session ended without the frontend asking (user Stop, source gone).
    Ended {
        ticket: u64,
    },
}

pub trait Streams {
    fn start(&mut self, request: StreamRequest);

    /// Stops a starting or started session; no event follows.
    fn stop(&mut self, ticket: u64);

    /// Moves finished starts and ended sessions into `events`. Called after
    /// every event batch.
    fn take_events(&mut self, events: &mut Vec<StreamEvent>);
}

pub fn from_environment() -> Box<dyn Streams> {
    if std::env::var_os("WM_TEST_PORTAL_STREAMS").is_some() {
        Box::new(Fake::default())
    } else {
        Box::new(Unavailable::default())
    }
}

/// No PipeWire producer in this build: every start fails.
#[derive(Default)]
struct Unavailable {
    failed: Vec<u64>,
}

impl Streams for Unavailable {
    fn start(&mut self, request: StreamRequest) {
        self.failed.push(request.ticket);
    }

    fn stop(&mut self, ticket: u64) {
        self.failed.retain(|&failed| failed != ticket);
    }

    fn take_events(&mut self, events: &mut Vec<StreamEvent>) {
        let failed = self.failed.drain(..);

        events.extend(failed.map(|ticket| StreamEvent::Failed { ticket }));
    }
}

/// Test hook: every start succeeds at once with one fake node.
#[derive(Default)]
struct Fake {
    started: Vec<StreamRequest>,
}

const FAKE_NODE_BASE: u32 = 100;
const FAKE_SERIAL_BASE: u64 = 1000;
const FAKE_OUTPUT_SIZE: (i32, i32) = (1920, 1080);

impl Streams for Fake {
    fn start(&mut self, request: StreamRequest) {
        self.started.push(request);
    }

    fn stop(&mut self, ticket: u64) {
        self.started.retain(|request| request.ticket != ticket);
    }

    fn take_events(&mut self, events: &mut Vec<StreamEvent>) {
        for request in self.started.drain(..) {
            let source = &request.selection.source;

            let size = match source {
                Source::Region { rect, .. } => (rect.width as i32, rect.height as i32),
                _ => FAKE_OUTPUT_SIZE,
            };

            let stream = StreamInfo {
                node_id: FAKE_NODE_BASE + request.ticket as u32,
                serial: FAKE_SERIAL_BASE + request.ticket,
                position: (0, 0),
                size,
                source_type: source.source_type(),
            };

            events.push(StreamEvent::Started {
                ticket: request.ticket,
                streams: vec![stream],
            });
        }
    }
}
