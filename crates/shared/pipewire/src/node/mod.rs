//! Client-node v6 state machine of a video source that drives its graph.
//!
//! [`ClientNode`] turns framed daemon messages into replies, encoded into
//! a caller-owned [`Outbox`], and [`Event`]s for the caller; it runs the
//! driver cycle in memory the caller maps. Behaviour follows libpipewire
//! 1.6.11 `src/modules/module-client-node/remote-node.c` (client side),
//! checked against `client-node.c` (daemon side) and
//! `src/pipewire/impl-node.c` (driver).
//!
//! Lifecycle:
//! 1. [`ClientNode::connect`] writes Core Hello, Client
//!    UpdateProperties, Core GetRegistry and a Core Sync.
//! 2. Pass every received message to [`ClientNode::handle`], drain
//!    [`ClientNode::next_event`], send the outbox. Map memory for
//!    [`Event::MapMemory`] before handling the next message: Transport and
//!    SetActivation read the mapped activation.
//! 3. When the Sync completes, the version gate runs: core version
//!    (CoreInfo), `client-node` factory version (registry). Only then is
//!    the node created: CreateObject, Update, PortUpdate. Transport
//!    gates the own activation and sends SetActive.
//! 4. Format, buffers and mixes are negotiated through PortSetParam,
//!    PortUseBuffers and PortSetMixInfo; see [`Event`].
//! 5. While started: [`ClientNode::driver_cycle`] per frame and
//!    [`ClientNode::cycle_complete`] when the own eventfd fires.
//! 6. [`ClientNode::destroy`] writes Core Destroy; then close the socket.
//!
//! Fail closed: a malformed message, a message for an unknown object, a
//! version mismatch, a daemon error or a removed node moves the node to
//! the failed state ([`Event::Failed`]); it then refuses every message
//! and command. Requests libpipewire answers with an error but survives
//! (unsupported format, AddPort, buffers without the alloc flag) get a
//! Core Error reply and change nothing. Partial init needs no cleanup:
//! the caller closes the connection, which frees everything daemon-side.

mod buffers;
mod commands;
mod config;
mod cycle;
mod dispatch;
mod event;
mod format;
mod graph;
mod handshake;
mod io;
mod params;
mod send;

use std::collections::VecDeque;

pub use buffers::{BufferLayout, MAX_BUFFERS, MAX_PLANES, MetaArea};
pub use config::{Config, DRM_FORMAT_MOD_LINEAR, MAX_DIMENSION, MAX_MODIFIERS, VideoFormat};
pub use cycle::CycleOutcome;
pub use event::{BufferRequest, Event, MemoryKind, NegotiatedFormat};
pub use graph::MAX_PEERS;
pub use io::{FdToken, Memory, Outbox, Plane};

use crate::activation::Driver;
use crate::protocol::Encoder;
use crate::{Error, Result};
use buffers::{BufferSet, SlotTable};
use config::Settings;
use graph::Graph;
use handshake::{Binding, Gate};
use params::FormatState;

/// Proxy id of the registry (`new_id` of GetRegistry).
pub const REGISTRY_ID: u32 = 2;

/// Proxy id of the client node (`new_id` of CreateObject).
pub const NODE_ID: u32 = 3;

/// Connection progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Waiting for the first Sync; the version gate collects facts.
    Handshake(Gate),
    /// The node exists daemon-side.
    Node,
    Failed,
    Destroyed,
}

/// Commanded node state (`SPA_NODE_COMMAND_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamState {
    /// No command yet.
    Idle,
    Running,
    Paused,
    Suspended,
}

/// Client side of one exported video-source node; see the module docs
/// for the lifecycle.
///
/// Invariants: buffers exist only with a negotiated format; the caller's
/// slots outlive buffer clears and are offered again while they match
/// the negotiated memory kind.
#[derive(Debug)]
pub struct ClientNode {
    settings: Settings,
    encoder: Encoder,
    phase: Phase,
    events: VecDeque<Event>,
    /// Registry facts about the node's global.
    binding: Binding,
    /// Memory blocks, activations, IO areas and mixes.
    graph: Graph,
    format: FormatState,
    /// Last serial bit sent in the port's param infos.
    param_serial: bool,
    /// Graph buffers of the current negotiation.
    buffers: Option<BufferSet>,
    /// Caller buffer slots, kept across buffer clears.
    slots: Option<SlotTable>,
    stream: StreamState,
    driver: Driver,
    /// The caller wants the node scheduled (SetActive value).
    want_active: bool,
    /// CreateObject was sent; destroy must remove the node.
    node_created: bool,
}

impl ClientNode {
    /// Starts a connection: validates `config` and writes the handshake
    /// messages into `outbox`.
    pub fn connect(config: &Config<'_>, outbox: &mut Outbox) -> Result<Self> {
        let mut node = Self {
            settings: Settings::new(config)?,
            encoder: Encoder::new(),
            phase: Phase::Destroyed,
            events: VecDeque::new(),
            binding: Binding::default(),
            graph: Graph::default(),
            format: FormatState::Unnegotiated,
            param_serial: false,
            buffers: None,
            slots: None,
            stream: StreamState::Idle,
            driver: Driver::new(),
            want_active: true,
            node_created: false,
        };

        node.start_handshake(outbox)?;

        Ok(node)
    }

    /// Next event for the caller, oldest first.
    pub fn next_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    /// Whether the node failed and refuses everything.
    pub fn is_failed(&self) -> bool {
        self.phase == Phase::Failed
    }

    /// The fixed stream format, once negotiated.
    pub fn negotiated_format(&self) -> Option<NegotiatedFormat> {
        match self.format {
            FormatState::Negotiated(negotiated) => Some(negotiated),
            _ => None,
        }
    }

    fn emit(&mut self, event: Event) {
        self.events.push_back(event);
    }

    /// Enters the failed state once and reports `error`.
    fn fail(&mut self, error: Error) {
        if self.phase == Phase::Failed {
            return;
        }

        self.phase = Phase::Failed;
        self.emit(Event::Failed(error));
    }

    /// Commands need a live node.
    fn require_node(&self) -> Result<()> {
        match self.phase {
            Phase::Node => Ok(()),
            Phase::Handshake(_) => Err(Error::State("node not created yet")),
            Phase::Failed => Err(Error::State("client node failed")),
            Phase::Destroyed => Err(Error::State("client node destroyed")),
        }
    }
}
