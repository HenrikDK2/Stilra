//! In-process fake PipeWire daemon for portal flows. Listens on
//! `<sandbox>/runtime/pipewire-0`; per accepted connection it records
//! what the portal sends, scripts the daemon side of a client-node
//! stream (version gate, memory, transport, graph, format, buffers,
//! Start) and plays the consumer node that takes frames. Scripted steps
//! are [`Stream`] methods so flows can add more. All fds sit in the
//! flow's epoll set; nothing sleeps or polls.
//!
//! Token layout from `PIPEWIRE_TOKEN`: 0 listener, `1 + 2i` socket and
//! `2 + 2i` consumer eventfd of stream `i`.
#![expect(
    dead_code,
    unused_imports,
    reason = "each portal flow uses a different subset"
)]

mod connection;
mod consumer;
mod memory;
mod messages;
mod records;
mod script;

pub use connection::{Stage, Stream};
pub use consumer::ReceivedFrame;
pub use records::{BufferPlane, ClientRecord, Params, Props};

use super::flow::{Flow, PIPEWIRE_TOKEN, PIPEWIRE_TOKEN_END};
use stilra_pipewire::{
    abi::{self, meta},
    pod::Rectangle,
};

use std::os::{fd::AsFd, unix::net::UnixListener};

/// Socket name libpipewire connects to in `$XDG_RUNTIME_DIR`.
const SOCKET_NAME: &str = "pipewire-0";

/// Streams the token range holds.
const MAX_STREAMS: u64 = (PIPEWIRE_TOKEN_END - PIPEWIRE_TOKEN - 1) / 2;

/// Mem ids: the node's own activation, the graph block, buffer metas.
pub const OWN_MEM: u32 = 1;
pub const GRAPH_MEM: u32 = 2;
pub const BUFFER_MEM: u32 = 3;

/// Graph block layout: consumer activation, `spa_io_buffers` of mix 0
/// and of an extra mix, then `spa_io_position`.
pub const GRAPH_SIZE: usize = 2 * 4096;
pub const CONSUMER_OFFSET: usize = 0;
pub const IO_OFFSET: usize = 4096;
pub const EXTRA_IO_OFFSET: usize = IO_OFFSET + 64;
pub const POSITION_OFFSET: usize = IO_OFFSET + 128;

/// Node id of the consumer and the mix it is linked through.
pub const CONSUMER_ID: u32 = 50;
pub const MIX_ID: u32 = 0;

/// Defaults of [`DaemonOptions`].
pub const GLOBAL_ID: u32 = 42;
pub const OBJECT_SERIAL: &str = "4242";
pub const FOLLOWER_CLOCK_ID: u32 = 77;
pub const BUFFER_COUNT: u32 = 4;

/// Damage regions per VideoDamage meta.
pub const DAMAGE_REGIONS: usize = 16;

/// Metas of every buffer, back to back (sizes are multiples of 8).
pub const METAS: [(u32, u32); 4] = [
    (meta::HEADER, meta::HEADER_SIZE as u32),
    (meta::VIDEO_CROP, meta::REGION_SIZE as u32),
    (
        meta::VIDEO_DAMAGE,
        (DAMAGE_REGIONS * meta::REGION_SIZE) as u32,
    ),
    (meta::CURSOR, CURSOR_META_SIZE as u32),
];

/// Offsets inside one buffer skeleton.
pub const HEADER_OFFSET: usize = 0;
pub const CROP_OFFSET: usize = HEADER_OFFSET + meta::HEADER_SIZE;
pub const DAMAGE_OFFSET: usize = CROP_OFFSET + meta::REGION_SIZE;
const CURSOR_META_SIZE: usize = meta::CURSOR_SIZE + meta::BITMAP_SIZE + 8;
pub const CURSOR_OFFSET: usize = DAMAGE_OFFSET + DAMAGE_REGIONS * meta::REGION_SIZE;
pub const CHUNK_OFFSET: usize = CURSOR_OFFSET + CURSOR_META_SIZE;
pub const SKELETON_SIZE: usize = CHUNK_OFFSET + abi::chunk::SIZE;

/// How the daemon answers each new connection.
#[derive(Clone, Debug)]
pub struct DaemonOptions {
    /// Core Info version; the portal accepts only the pinned one.
    pub version: String,
    /// Global id in BoundProps; also the own activation's clock id.
    pub global_id: u32,
    pub serial: String,
    /// Position `clock.id`: the global id drives, anything else follows.
    pub clock_id: u32,
    /// Buffers in PortUseBuffers.
    pub buffers: u32,
    /// Format size; `None` takes the announced EnumFormat maximum.
    pub format_size: Option<Rectangle>,
    /// Run the negotiation script on its own; else flows call the steps.
    pub auto: bool,
    pub consumer: ConsumerMode,
}

/// How the consumer node handles the buffers it takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConsumerMode {
    /// Holds the frame and keeps its cycle open until
    /// [`Stream::release`] hands the buffer back.
    #[default]
    Sync,
    /// Finishes its cycle at once and leaves the frame in
    /// `spa_io_buffers` (`HAVE_DATA`) until [`Stream::release`].
    Async,
    /// Keeps every buffer like an app with downstream queues: answers
    /// `SPA_ID_INVALID` until [`Stream::give_back`], then hands buffers
    /// back one per cycle as `pw_stream`'s `impl_node_process_input`.
    Hold,
}

impl Default for DaemonOptions {
    fn default() -> Self {
        Self {
            version: abi::PIPEWIRE_VERSION.into(),
            global_id: GLOBAL_ID,
            serial: OBJECT_SERIAL.into(),
            clock_id: GLOBAL_ID,
            buffers: BUFFER_COUNT,
            format_size: None,
            auto: true,
            consumer: ConsumerMode::Sync,
        }
    }
}

impl DaemonOptions {
    /// Another node ([`FOLLOWER_CLOCK_ID`]) drives the portal's node.
    pub fn follower() -> Self {
        Self {
            clock_id: FOLLOWER_CLOCK_ID,
            ..Self::default()
        }
    }

    /// The portal's node drives the graph.
    pub fn drives(&self) -> bool {
        self.clock_id == self.global_id
    }
}

/// Index of an accepted connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamId(pub usize);

pub struct FakePipewire {
    listener: UnixListener,
    /// Applied to connections accepted from now on.
    pub options: DaemonOptions,
    streams: Vec<Stream>,
}

impl FakePipewire {
    pub fn stream(&mut self, id: StreamId) -> &mut Stream {
        &mut self.streams[id.0]
    }

    pub fn stream_ref(&self, id: StreamId) -> &Stream {
        &self.streams[id.0]
    }

    /// Connections accepted so far.
    pub fn accepted(&self) -> usize {
        self.streams.len()
    }
}

impl Flow {
    /// Starts the fake daemon; attach before spawning the portal.
    pub fn attach_pipewire(&mut self, options: DaemonOptions) {
        let path = self.sandbox.directory.join("runtime").join(SOCKET_NAME);
        let listener = UnixListener::bind(path).unwrap();

        self.poll.watch(listener.as_fd(), PIPEWIRE_TOKEN).unwrap();
        self.pipewire = Some(FakePipewire {
            listener,
            options,
            streams: Vec::new(),
        });
    }

    pub fn pipewire(&mut self) -> &mut FakePipewire {
        self.pipewire.as_mut().expect("fake pipewire attached")
    }

    fn pipewire_ref(&self) -> &FakePipewire {
        self.pipewire.as_ref().expect("fake pipewire attached")
    }

    /// Dispatches readiness of token `PIPEWIRE_TOKEN + offset`.
    pub(super) fn pipewire_ready(&mut self, offset: u64) {
        let pipewire = self.pipewire.as_mut().expect("pipewire watched");

        if offset == 0 {
            let (socket, _) = pipewire.listener.accept().unwrap();
            let index = pipewire.streams.len() as u64;

            assert!(index < MAX_STREAMS, "too many pipewire connections");

            let stream = Stream::new(socket, pipewire.options.clone());
            let base = PIPEWIRE_TOKEN + 1 + 2 * index;

            self.poll.watch(stream.socket_fd(), base).unwrap();
            self.poll.watch(stream.consumer_fd(), base + 1).unwrap();
            pipewire.streams.push(stream);

            return;
        }

        let stream = &mut pipewire.streams[((offset - 1) / 2) as usize];

        if offset.is_multiple_of(2) {
            stream.consumer_ready();
            return;
        }

        stream.read_ready();

        // A closed socket and the eventfd the portal holds a dup of stay
        // in the epoll set until removed.
        if stream.closed {
            self.poll.unwatch(stream.socket_fd()).unwrap();
            self.poll.unwatch(stream.consumer_fd()).unwrap();
        }
    }

    /// Waits until connection `index` is accepted.
    pub fn pipewire_stream(&mut self, index: usize) -> StreamId {
        self.until(|flow| flow.pipewire_ref().accepted() > index);

        StreamId(index)
    }

    /// Runs the event loop until `done` holds for the stream.
    pub fn wait_stream(&mut self, id: StreamId, done: impl Fn(&Stream) -> bool) {
        self.until(|flow| done(flow.pipewire_ref().stream_ref(id)));
    }

    /// Waits for the next frame the consumer took; release it with
    /// [`Stream::release`] to let the next cycle run.
    pub fn next_frame(&mut self, id: StreamId) -> ReceivedFrame {
        self.wait_stream(id, |stream| !stream.frames.is_empty());

        let stream = self.pipewire().stream(id);

        stream.frames.pop_front().unwrap()
    }
}
