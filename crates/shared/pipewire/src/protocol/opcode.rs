//! Method and event opcodes per interface.

/// Core methods, client to daemon (`PW_CORE_METHOD_*`,
/// `src/pipewire/core.h`).
pub mod core_method {
    pub const HELLO: u8 = 1;
    pub const SYNC: u8 = 2;
    pub const PONG: u8 = 3;
    pub const ERROR: u8 = 4;
    pub const GET_REGISTRY: u8 = 5;
    pub const CREATE_OBJECT: u8 = 6;
    pub const DESTROY: u8 = 7;
}

/// Core events, daemon to client (`PW_CORE_EVENT_*`,
/// `src/pipewire/core.h`).
pub mod core_event {
    pub const INFO: u8 = 0;
    pub const DONE: u8 = 1;
    pub const PING: u8 = 2;
    pub const ERROR: u8 = 3;
    pub const REMOVE_ID: u8 = 4;
    pub const BOUND_ID: u8 = 5;
    pub const ADD_MEM: u8 = 6;
    pub const REMOVE_MEM: u8 = 7;
    pub const BOUND_PROPS: u8 = 8;
}

/// Client methods (`PW_CLIENT_METHOD_*`, `src/pipewire/client.h`).
pub mod client_method {
    pub const UPDATE_PROPERTIES: u8 = 2;
}

/// Client events (`PW_CLIENT_EVENT_*`, `src/pipewire/client.h`).
pub mod client_event {
    pub const INFO: u8 = 0;
    pub const PERMISSIONS: u8 = 1;
}

/// Registry methods (`PW_REGISTRY_METHOD_*`, `src/pipewire/core.h`).
pub mod registry_method {
    pub const BIND: u8 = 1;
}

/// Registry events (`PW_REGISTRY_EVENT_*`, `src/pipewire/core.h`).
pub mod registry_event {
    pub const GLOBAL: u8 = 0;
    pub const GLOBAL_REMOVE: u8 = 1;
}

/// Client-node methods (`PW_CLIENT_NODE_METHOD_*`,
/// `src/pipewire/extensions/client-node.h`).
pub mod client_node_method {
    pub const GET_NODE: u8 = 1;
    pub const UPDATE: u8 = 2;
    pub const PORT_UPDATE: u8 = 3;
    pub const SET_ACTIVE: u8 = 4;
    pub const EVENT: u8 = 5;
    pub const PORT_BUFFERS: u8 = 6;
}

/// Client-node events (`PW_CLIENT_NODE_EVENT_*`,
/// `src/pipewire/extensions/client-node.h`).
pub mod client_node_event {
    pub const TRANSPORT: u8 = 0;
    pub const SET_PARAM: u8 = 1;
    pub const SET_IO: u8 = 2;
    pub const EVENT: u8 = 3;
    pub const COMMAND: u8 = 4;
    pub const ADD_PORT: u8 = 5;
    pub const REMOVE_PORT: u8 = 6;
    pub const PORT_SET_PARAM: u8 = 7;
    pub const PORT_USE_BUFFERS: u8 = 8;
    pub const PORT_SET_IO: u8 = 9;
    pub const SET_ACTIVATION: u8 = 10;
    pub const PORT_SET_MIX_INFO: u8 = 11;
}

/// Footer entries the daemon appends after a message payload
/// (`FOOTER_CORE_OPCODE_*`,
/// `src/modules/module-protocol-native/protocol-footer.h`).
pub mod footer {
    /// Server registry generation, a Long.
    pub const GENERATION: u32 = 0;
}
