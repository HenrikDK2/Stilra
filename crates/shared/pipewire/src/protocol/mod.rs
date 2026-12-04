//! Native protocol v3 messages a video-source client exchanges with the
//! daemon: Core, Client, Registry and client-node v6.
//!
//! Field order and types follow
//! `src/modules/module-protocol-native/protocol-native.c` and
//! `src/modules/module-client-node/protocol-native.c`.
//!
//! Encode with [`Encoder::encode`] into a caller-owned buffer: it writes
//! header and payload and numbers messages. Decode a framed message from
//! [`crate::frame::decode`] with [`decode`], naming the interface of the
//! addressed object id. Fds appear as indices into the fds that arrived
//! with the message; decoding fails when an index is not below the
//! header's `n_fds`.

mod buffers;
mod core_events;
mod decode;
mod encode;
pub mod flags;
mod node_events;
mod node_methods;
pub mod opcode;
mod reader;

pub use buffers::{Buffer, BufferMeta, Buffers, DataDesc, Datas, Metas};
pub use core_events::{ClientEvent, CoreEvent, CoreInfo, Permission, Permissions, RegistryEvent};
pub use decode::{DaemonEvent, DaemonMessage, decode};
pub use encode::{ClientMessage, Encoder, Props, Sent};
pub use node_events::ClientNodeEvent;
pub use node_methods::{BufferData, NodeInfo, ParamInfo, PortInfo};

/// Object id of the core proxy (`PW_ID_CORE`, `src/pipewire/core.h`).
pub const CORE_ID: u32 = 0;

/// Object id of the client proxy (`PW_ID_CLIENT`, `src/pipewire/core.h`).
pub const CLIENT_ID: u32 = 1;

/// `SPA_ID_INVALID` (`spa/include/spa/utils/defs.h`): "no id", for
/// example the mem id of a removed IO area.
pub const ID_INVALID: u32 = u32::MAX;

/// Factory that creates client nodes.
pub const CLIENT_NODE_FACTORY: &str = "client-node";

/// Interface of a proxy object; tells [`decode`] how to read its events.
///
/// Type names and versions from `src/pipewire/core.h`, `client.h` and
/// `extensions/client-node.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interface {
    Core,
    Client,
    Registry,
    ClientNode,
}

impl Interface {
    /// Type name (`PW_TYPE_INTERFACE_*`), as passed to CreateObject/Bind.
    pub fn type_name(self) -> &'static str {
        match self {
            Self::Core => "PipeWire:Interface:Core",
            Self::Client => "PipeWire:Interface:Client",
            Self::Registry => "PipeWire:Interface:Registry",
            Self::ClientNode => "PipeWire:Interface:ClientNode",
        }
    }

    /// Interface version this codec speaks (`PW_VERSION_*`).
    pub fn version(self) -> u32 {
        match self {
            Self::Core => 4,
            Self::Client => 3,
            Self::Registry => 3,
            Self::ClientNode => 6,
        }
    }
}

/// Port direction (`enum spa_direction`, `spa/include/spa/utils/defs.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Input = 0,
    Output = 1,
}

impl Direction {
    /// Wire value.
    pub fn raw(self) -> u32 {
        self as u32
    }

    /// Direction for a wire value; `None` for anything else.
    pub fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Input),
            1 => Some(Self::Output),
            _ => None,
        }
    }
}

/// Decoder limits from `src/modules/module-client-node/protocol-native.c`
/// and `module-protocol-native/connection.h`; larger counts fail with
/// [`crate::Error::TooLarge`].
pub mod limits {
    /// `MAX_BUFFERS`: buffers per PortUseBuffers.
    pub const MAX_BUFFERS: usize = 64;
    /// `MAX_METAS`: metas per buffer.
    pub const MAX_METAS: usize = 16;
    /// `MAX_DATAS`: datas per buffer.
    pub const MAX_DATAS: usize = 256;
    /// `MAX_PERMISSIONS`: entries per Client Permissions event.
    pub const MAX_PERMISSIONS: usize = 4096;
    /// `MAX_PARAM_INFO`: param infos per node or port info.
    pub const MAX_PARAM_INFO: usize = 128;
}
