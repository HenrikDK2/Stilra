//! Client-node v6 state machine of a video source that drives or
//! follows its graph.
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
//!    UpdateProperties and the node: Core CreateObject `client-node`
//!    (version 6), Update, PortUpdate. No registry is used.
//! 2. Pass every received message to [`ClientNode::handle`], drain
//!    [`ClientNode::next_event`], send the outbox. Map memory for
//!    [`Event::MapMemory`] before handling the next message: Transport and
//!    SetActivation read the mapped activation.
//! 3. Core Info runs the version gate (version string equals
//!    [`crate::abi::PIPEWIRE_VERSION`]); core BoundProps reports the
//!    node's global id and `object.serial` ([`Event::NodeBound`]).
//!    Transport gates the own activation and sends SetActive.
//! 4. Format, buffers and mixes are negotiated through PortSetParam,
//!    PortUseBuffers and PortSetMixInfo; see [`Event`].
//! 5. While started and driving ([`ClientNode::is_driving`]):
//!    [`ClientNode::driver_cycle`] per frame and
//!    [`ClientNode::cycle_complete`] when the own eventfd fires. While
//!    started and following: [`ClientNode::follower_cycle`] when the own
//!    eventfd fires, with the newest ready frame.
//! 6. [`ClientNode::destroy`] writes Core Destroy; then close the socket.
//!
//! Fail closed: a malformed message, a message for an unknown object, a
//! version mismatch, a daemon error or a removed node moves the node to
//! the failed state ([`Event::Failed`]); it then refuses every message
//! and command. Requests libpipewire answers with an error but survives
//! (unsupported format, AddPort) get a Core Error reply and change
//! nothing. Partial init needs no cleanup:
//! the caller closes the connection, which frees everything daemon-side.

mod buffers;
mod commands;
mod config;
mod cycle;
mod dispatch;
mod event;
mod follower;
mod format;
mod graph;
mod handshake;
mod io;
mod mix;
mod params;
#[cfg(test)]
mod pong_tests;
mod send;
mod serials;

use std::collections::VecDeque;

pub use buffers::{BufferLayout, MAX_BUFFERS, MAX_PLANES, MetaArea};
pub use config::{Config, DRM_FORMAT_MOD_LINEAR, MAX_DIMENSION, MAX_MODIFIERS, VideoFormat};
pub use cycle::CycleOutcome;
pub use event::{BufferRequest, Event, MemoryKind, NegotiatedFormat};
pub use graph::MAX_PEERS;
pub use io::{FdToken, Memory, Outbox, Plane};
pub use mix::MAX_EXTRA_VIEWERS;

use crate::activation::Driver;
use crate::protocol::Encoder;
use crate::{Error, Result};
use buffers::{BufferSet, SlotTable};
use config::Settings;
use graph::Graph;
use handshake::Handshake;
use params::FormatState;
use serials::ParamSerials;

/// Proxy id of the client node (`new_id` of CreateObject). The daemon
/// requires new ids in order: core is 0, client 1.
pub const NODE_ID: u32 = 2;

/// Connection progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The node was created; it lives until failure or destroy.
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
    /// Version gate and the node's global.
    handshake: Handshake,
    /// Memory blocks, activations, IO areas and mixes.
    graph: Graph,
    format: FormatState,
    /// Modifier choice announced first in EnumFormat; kept after the
    /// final Format, as xdg-desktop-portal-wlr does, so EnumFormat does
    /// not change and restart negotiation.
    fixated: Option<NegotiatedFormat>,
    /// Content and serial bit per port param info.
    param_serials: ParamSerials,
    /// Graph buffers of the current negotiation.
    buffers: Option<BufferSet>,
    /// Caller buffer slots, kept across buffer clears.
    slots: Option<SlotTable>,
    /// Pongs (id, seq) held while PortBuffers is outstanding.
    held_pongs: Vec<(u32, i32)>,
    stream: StreamState,
    driver: Driver,
    /// The caller wants the node scheduled (SetActive value).
    want_active: bool,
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
            handshake: Handshake::default(),
            graph: Graph::default(),
            format: FormatState::Unnegotiated,
            fixated: None,
            param_serials: ParamSerials::default(),
            buffers: None,
            slots: None,
            held_pongs: Vec::new(),
            stream: StreamState::Idle,
            driver: Driver::new(),
            want_active: true,
        };

        node.start_handshake(outbox)?;
        node.phase = Phase::Node;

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
            Phase::Failed => Err(Error::State("client node failed")),
            Phase::Destroyed => Err(Error::State("client node destroyed")),
        }
    }
}
