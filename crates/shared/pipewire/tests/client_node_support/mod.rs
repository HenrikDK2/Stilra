//! Scripted daemon for client-node tests: builds daemon messages, feeds
//! them to a [`ClientNode`], decodes what it sends and provides plain
//! byte regions as mapped memory.

#![allow(
    dead_code,
    unused_imports,
    reason = "each test file uses a different subset"
)]

mod buffers;
mod messages;
mod params;

#[path = "../protocol_support/mod.rs"]
mod protocol_support;

pub use buffers::*;
pub use messages::*;
pub use params::*;

pub use protocol_support::{int, message};

use shared_pipewire::Result;
use shared_pipewire::abi::activation;
use shared_pipewire::frame::{self, MessageHeader};
use shared_pipewire::node::{
    ClientNode, Config, DRM_FORMAT_MOD_LINEAR, Event, Memory, Outbox, VideoFormat,
};

use shared_pipewire::pod::{Fields, Pod, Rectangle};
use shared_pipewire::protocol::{ClientMessage, Encoder};
use shared_pipewire::shm::SharedWords;

pub use shared_pipewire::node::{NODE_ID, REGISTRY_ID};

/// Done seq answering the handshake Sync (fourth message, seq 3).
pub const HANDSHAKE_DONE_SEQ: i32 = 0x4000_0003;

/// Mem id of the block holding the node's own activation.
pub const OWN_MEM: u32 = 1;

/// Mem id of the block holding peer activations and IO areas.
pub const GRAPH_MEM: u32 = 2;

/// Mem id of the block holding buffer metas and chunks.
pub const BUFFER_MEM: u32 = 3;

pub const GRAPH_SIZE: usize = 2 * 4096;

/// Peer activation offset in [`GRAPH_MEM`]; IO buffers area offset.
pub const PEER_OFFSET: usize = 0;

pub const IO_OFFSET: usize = 4096;

pub const MAX_SIZE: Rectangle = Rectangle {
    width: 1920,
    height: 1080,
};

pub const FORMATS: [VideoFormat; 2] = [VideoFormat::Bgrx, VideoFormat::Bgra];

pub const MODIFIERS: [u64; 2] = [DRM_FORMAT_MOD_LINEAR, 0x0200_0000_0000_0001];

pub const CLIENT_PROPS: [(&str, &str); 1] = [("application.name", "wm-portal")];

/// Config with DmaBuf modifiers and the cursor meta.
pub fn config() -> Config<'static> {
    Config {
        client_props: &CLIENT_PROPS,
        node_name: "wm-share-7",
        node_description: "wm: DP-1",
        formats: &FORMATS,
        max_size: MAX_SIZE,
        max_framerate: 60,
        dmabuf_modifiers: &MODIFIERS,
        cursor_meta: true,
    }
}

/// Config without DmaBuf.
pub fn memfd_config() -> Config<'static> {
    Config {
        dmabuf_modifiers: &[],
        cursor_meta: false,
        ..config()
    }
}

/// Plain byte blocks standing in for the caller's mappings.
#[derive(Default)]
pub struct TestMemory {
    blocks: Vec<(u32, Vec<u8>)>,
}

impl TestMemory {
    pub fn map(&mut self, mem_id: u32, bytes: Vec<u8>) {
        self.blocks.push((mem_id, bytes));
    }

    pub fn block(&mut self, mem_id: u32) -> &mut Vec<u8> {
        let index = self.blocks.iter().position(|(id, _)| *id == mem_id);

        &mut self.blocks[index.expect("block mapped")].1
    }
}

impl Memory for TestMemory {
    type Region = [u8];

    fn region(&mut self, mem_id: u32) -> Option<&mut [u8]> {
        self.blocks
            .iter_mut()
            .find(|(id, _)| *id == mem_id)
            .map(|(_, bytes)| bytes.as_mut_slice())
    }
}

/// An activation block with `server_version` set to `version`.
pub fn activation_block(size: usize, version: u32) -> Vec<u8> {
    let mut block = vec![0; size];
    block
        .store_u32(activation::SERVER_VERSION, version)
        .unwrap();

    block
}

/// One message the node sent.
pub struct Sent {
    pub header: MessageHeader,
    pub payload: Vec<u8>,
}

impl Sent {
    pub fn fields(&self) -> Fields<'_> {
        let (body, _) = Pod::parse_prefix(&self.payload).unwrap();

        body.as_struct().unwrap()
    }
}

/// A node with memory and outbox, driven like the portal drives it.
pub struct Harness {
    pub node: ClientNode,
    pub memory: TestMemory,
    pub outbox: Outbox,
}

impl Harness {
    pub fn connect(config: &Config<'_>) -> Self {
        let mut outbox = Outbox::new();
        let node = ClientNode::connect(config, &mut outbox).unwrap();

        Self {
            node,
            memory: TestMemory::default(),
            outbox,
        }
    }

    /// Connected, gate passed, node created; sent messages and events
    /// drained.
    pub fn created(config: &Config<'_>) -> Self {
        let mut harness = Self::connect(config);
        harness.feed(&core_info("1.6.11")).unwrap();
        harness.feed(&factory_global("6")).unwrap();
        harness.feed(&done(HANDSHAKE_DONE_SEQ)).unwrap();
        harness.take_sent();
        harness.take_events();

        harness
    }

    /// Created, with own activation mapped and Transport handled.
    pub fn transported(config: &Config<'_>) -> Self {
        let mut harness = Self::created(config);
        harness.add_mem(OWN_MEM, activation_block(activation::SIZE, 1));
        harness.feed(&transport(OWN_MEM, 0)).unwrap();
        harness.take_sent();
        harness.take_events();

        harness
    }

    pub fn add_mem(&mut self, mem_id: u32, bytes: Vec<u8>) {
        self.feed(&add_mem(mem_id)).unwrap();
        self.memory.map(mem_id, bytes);
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Result<()> {
        let frame = frame::decode(bytes, frame::MAX_PAYLOAD_SIZE)?.expect("complete message");

        self.node.handle(&frame, &mut self.memory, &mut self.outbox)
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::iter::from_fn(|| self.node.next_event()).collect()
    }

    /// Decodes and clears the outbox bytes (fds stay).
    pub fn take_sent(&mut self) -> Vec<Sent> {
        let mut sent = Vec::new();
        let mut rest = self.outbox.bytes.as_slice();

        while let Some(frame) = frame::decode(rest, frame::MAX_PAYLOAD_SIZE).unwrap() {
            sent.push(Sent {
                header: frame.header,
                payload: frame.payload.to_vec(),
            });
            rest = &rest[frame.consumed..];
        }

        assert!(rest.is_empty(), "outbox holds a partial message");
        self.outbox.bytes.clear();

        sent
    }
}

/// Bytes of `messages` as a fresh encoder numbers them from `first_seq`.
pub fn encoded(first_seq: u32, messages: &[ClientMessage<'_>]) -> Vec<u8> {
    let mut encoder = Encoder::new();
    let mut scratch = Vec::new();

    for _ in 0..first_seq {
        encoder
            .encode(&mut scratch, &ClientMessage::Sync { id: 0 })
            .unwrap();
    }

    let mut out = Vec::new();

    for message in messages {
        encoder.encode(&mut out, message).unwrap();
    }

    out
}
