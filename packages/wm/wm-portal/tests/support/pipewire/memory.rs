//! Memfd blocks the fake daemon shares with the portal: the node's own
//! activation, the graph block (consumer activation, IO areas) and the
//! buffer metas. Every shared word goes through [`SharedMapping`] atomics.
use super::{
    DaemonOptions, EXTRA_IO_OFFSET, GRAPH_SIZE, IO_OFFSET, POSITION_OFFSET, SKELETON_SIZE,
};

use stilra_pipewire::{
    Error, Result,
    abi::{self, activation, clock, position, status},
    activation::Activation,
    node::MAX_BUFFERS,
    protocol::ID_INVALID,
    shm::SharedWords,
};

use std::{
    fs::File,
    os::fd::{AsFd, BorrowedFd},
};

use stilra_sys::{memory::anonymous_file, shared_mapping::SharedMapping};

const PAGE_SIZE: usize = 4096;

/// Offset of `position.clock.id` inside an activation.
const ACTIVATION_CLOCK_ID: usize = activation::POSITION + position::CLOCK + clock::ID;

/// One memfd and its read-write mapping.
pub struct Block {
    file: File,
    mapping: SharedMapping,
}

impl Block {
    /// A zeroed block of at least `size` bytes, rounded up to whole pages.
    pub fn new(size: usize) -> Self {
        let size = size.next_multiple_of(PAGE_SIZE);
        let file = anonymous_file().unwrap();

        file.set_len(size as u64).unwrap();

        let mapping = SharedMapping::read_write(&file, size).unwrap();

        Self { file, mapping }
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }

    pub fn mapping(&self) -> &SharedMapping {
        &self.mapping
    }

    pub fn words(&self) -> Words<'_> {
        Words(&self.mapping)
    }
}

/// [`SharedWords`] over a mapping, for the `stilra_pipewire` activation
/// and IO helpers.
pub struct Words<'a>(&'a SharedMapping);

impl Words<'_> {
    /// Activation view at `base`; panics outside the block.
    pub fn activation(&mut self, base: usize) -> Activation<'_, Self> {
        Activation::new(self, base).unwrap()
    }
}

fn out_of_bounds(offset: usize, size: usize) -> impl FnOnce(std::io::Error) -> Error {
    move |_| Error::OutOfBounds { offset, size }
}

impl SharedWords for Words<'_> {
    fn byte_len(&self) -> usize {
        self.0.len()
    }

    fn load_u32(&self, offset: usize) -> Result<u32> {
        self.0.load_u32(offset).map_err(out_of_bounds(offset, 4))
    }

    fn store_u32(&mut self, offset: usize, value: u32) -> Result<()> {
        self.0
            .store_u32(offset, value)
            .map_err(out_of_bounds(offset, 4))
    }

    fn load_u64(&self, offset: usize) -> Result<u64> {
        self.0.load_u64(offset).map_err(out_of_bounds(offset, 8))
    }

    fn store_u64(&mut self, offset: usize, value: u64) -> Result<()> {
        self.0
            .store_u64(offset, value)
            .map_err(out_of_bounds(offset, 8))
    }

    fn compare_exchange_u32(&mut self, offset: usize, current: u32, new: u32) -> Result<bool> {
        self.0
            .compare_exchange_u32(offset, current, new)
            .map_err(out_of_bounds(offset, 4))
    }

    fn swap_u32(&mut self, offset: usize, value: u32) -> Result<u32> {
        self.0
            .swap_u32(offset, value)
            .map_err(out_of_bounds(offset, 4))
    }

    fn fetch_sub_u32(&mut self, offset: usize, value: u32) -> Result<u32> {
        self.0
            .fetch_sub_u32(offset, value)
            .map_err(out_of_bounds(offset, 4))
    }
}

/// Writes the pinned `server_version`, as the daemon does for every
/// activation it creates.
fn stamp_server_version(words: &mut Words<'_>, base: usize) {
    words
        .store_u32(
            base + activation::SERVER_VERSION,
            abi::NODE_ACTIVATION_VERSION,
        )
        .unwrap();
}

/// The node's own `pw_node_activation`: `INACTIVE` (Start makes it
/// schedulable), clock id = global id as the daemon sets at register,
/// one required signal (the consumer) for when it is its own target.
pub fn own_block(options: &DaemonOptions) -> Block {
    let block = Block::new(activation::SIZE);
    let mut words = block.words();

    stamp_server_version(&mut words, 0);
    words
        .store_u32(activation::STATUS, activation::STATUS_INACTIVE)
        .unwrap();
    words
        .store_u32(ACTIVATION_CLOCK_ID, options.global_id)
        .unwrap();
    words.store_i32(activation::STATE0_REQUIRED, 1).unwrap();

    block
}

/// Consumer activation at 0, `spa_io_buffers` of mix 0 and of the extra
/// mix, and the `spa_io_position` whose `clock.id` names the driver.
pub fn graph_block(options: &DaemonOptions) -> Block {
    let block = Block::new(GRAPH_SIZE);
    let mut words = block.words();

    stamp_server_version(&mut words, 0);
    words
        .store_u32(activation::STATUS, activation::STATUS_FINISHED)
        .unwrap();
    words.store_i32(activation::STATE0_REQUIRED, 1).unwrap();
    words
        .store_u32(activation::ACTIVE_DRIVER_ID, options.clock_id)
        .unwrap();

    for io in [IO_OFFSET, EXTRA_IO_OFFSET] {
        words
            .store_u32(io + abi::io_buffers::STATUS, status::NEED_DATA)
            .unwrap();
        words
            .store_u32(io + abi::io_buffers::BUFFER_ID, ID_INVALID)
            .unwrap();
    }

    let position_clock_id = POSITION_OFFSET + position::CLOCK + clock::ID;

    words
        .store_u32(position_clock_id, options.clock_id)
        .unwrap();

    block
}

/// Metas and chunks of the most buffers a node accepts, one skeleton
/// each.
pub fn buffer_block() -> Block {
    Block::new(MAX_BUFFERS * SKELETON_SIZE)
}
