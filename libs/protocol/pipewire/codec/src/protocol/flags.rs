//! Flag and mask bits carried in client-node messages. Param info flags
//! are [`crate::pod::ids::param_info`].

/// `change_mask` of ClientNode Update (`PW_CLIENT_NODE_UPDATE_*`,
/// `src/pipewire/extensions/client-node.h`).
pub mod node_update {
    pub const PARAMS: u32 = 1 << 0;
    pub const INFO: u32 = 1 << 1;
}

/// `change_mask` of ClientNode PortUpdate
/// (`PW_CLIENT_NODE_PORT_UPDATE_*`, `src/pipewire/extensions/client-node.h`).
pub mod port_update {
    pub const PARAMS: u32 = 1 << 0;
    pub const INFO: u32 = 1 << 1;
}

/// `spa_node_info.change_mask` (`SPA_NODE_CHANGE_MASK_*`,
/// `spa/include/spa/node/node.h`).
pub mod node_change {
    pub const FLAGS: u64 = 1 << 0;
    pub const PROPS: u64 = 1 << 1;
    pub const PARAMS: u64 = 1 << 2;
}

/// `spa_node_info.flags` (`SPA_NODE_FLAG_*`, `spa/include/spa/node/node.h`).
pub mod node_flag {
    pub const RT: u64 = 1 << 0;
    pub const ASYNC: u64 = 1 << 6;
}

/// `spa_port_info.change_mask` (`SPA_PORT_CHANGE_MASK_*`,
/// `spa/include/spa/node/node.h`).
pub mod port_change {
    pub const FLAGS: u64 = 1 << 0;
    pub const RATE: u64 = 1 << 1;
    pub const PROPS: u64 = 1 << 2;
    pub const PARAMS: u64 = 1 << 3;
}

/// `spa_port_info.flags` (`SPA_PORT_FLAG_*`, `spa/include/spa/node/node.h`).
pub mod port_flag {
    pub const CAN_ALLOC_BUFFERS: u64 = 1 << 2;
    pub const LIVE: u64 = 1 << 5;
}

/// PortUseBuffers `flags` (`SPA_NODE_BUFFERS_FLAG_*`,
/// `spa/include/spa/node/node.h`).
pub mod use_buffers {
    /// The port allocates buffer memory and answers with PortBuffers.
    pub const ALLOC: u32 = 1 << 0;
}

/// Core AddMem `flags` (`enum pw_memblock_flags`, `src/pipewire/mem.h`).
pub mod mem {
    pub const READABLE: u32 = 1 << 0;
    pub const WRITABLE: u32 = 1 << 1;
    pub const SEAL: u32 = 1 << 2;
    pub const MAP: u32 = 1 << 3;
    pub const DONT_CLOSE: u32 = 1 << 4;
    pub const DONT_NOTIFY: u32 = 1 << 5;
    pub const UNMAPPABLE: u32 = 1 << 6;
}
