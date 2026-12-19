//! Memory blocks the daemon shares with `AddMem`, mapped through
//! `stilra-sys` [`SharedMapping`] and exposed to the client node as
//! [`Memory`] regions with real atomics.

use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::abi::data_type;
use crate::node::Memory;
use crate::protocol::flags::mem;
use crate::shm::{SharedWords, word_range};
use crate::{Error, Result};
use stilra_sys::shared_mapping::SharedMapping;

const U32_SIZE: usize = size_of::<u32>();

const U64_SIZE: usize = size_of::<u64>();

/// One mapped block. The mapping starts at byte 0 of the block's fd and
/// covers the whole file, so daemon offsets index it directly.
pub(super) struct MappedBlock {
    mapping: SharedMapping,
    /// The daemon shrank the file under an access; see [`MappedBlock::guarded`].
    truncated: AtomicBool,
}

impl MappedBlock {
    /// Copies `source` into the block at `offset`.
    pub(super) fn write_bytes(&self, offset: usize, source: &[u8]) -> Result<()> {
        let inside = offset
            .checked_add(source.len())
            .is_some_and(|end| end <= self.mapping.len());

        if !inside {
            return Err(out_of_bounds(offset, source.len()));
        }

        self.guarded(|mapping| mapping.write(offset, source).map_err(read_only))
    }

    /// Runs `access` with SIGBUS contained: the daemon does not seal its memfds
    /// against shrinking, so a truncation mid-access turns the mapping into
    /// private pages and fails the access instead of killing this process.
    fn guarded<T>(&self, access: impl FnOnce(&SharedMapping) -> Result<T>) -> Result<T> {
        let truncated = || Error::State("memory block truncated");

        // After a truncation the mapping holds private pages; every later
        // access would silently succeed on stale data, so the block stays failed.
        if self.truncated.load(Ordering::Acquire) {
            return Err(truncated());
        }

        let guard = self.mapping.guard().map_err(|_| truncated())?;
        let result = access(&self.mapping);

        if guard.finish().is_err() {
            self.truncated.store(true, Ordering::Release);
            return Err(truncated());
        }

        result
    }

    /// Checks `size` bytes at `offset` as one aligned word; every word
    /// access goes through here so errors carry the codec's variants.
    fn checked(&self, offset: usize, size: usize) -> Result<()> {
        word_range(self.mapping.len(), offset, size).map(|_| ())
    }
}

/// Any remaining mapping failure after the bounds and alignment checks
/// means the block was mapped read-only.
fn read_only(_: io::Error) -> Error {
    Error::State("memory block is read-only")
}

fn out_of_bounds(offset: usize, size: usize) -> Error {
    Error::OutOfBounds { offset, size }
}

impl SharedWords for MappedBlock {
    fn byte_len(&self) -> usize {
        self.mapping.len()
    }

    fn load_u32(&self, offset: usize) -> Result<u32> {
        self.checked(offset, U32_SIZE)?;

        self.guarded(|mapping| {
            mapping
                .load_u32(offset)
                .map_err(|_| out_of_bounds(offset, U32_SIZE))
        })
    }

    fn store_u32(&mut self, offset: usize, value: u32) -> Result<()> {
        self.checked(offset, U32_SIZE)?;

        self.guarded(|mapping| mapping.store_u32(offset, value).map_err(read_only))
    }

    fn load_u64(&self, offset: usize) -> Result<u64> {
        self.checked(offset, U64_SIZE)?;

        self.guarded(|mapping| {
            mapping
                .load_u64(offset)
                .map_err(|_| out_of_bounds(offset, U64_SIZE))
        })
    }

    fn store_u64(&mut self, offset: usize, value: u64) -> Result<()> {
        self.checked(offset, U64_SIZE)?;

        self.guarded(|mapping| mapping.store_u64(offset, value).map_err(read_only))
    }

    fn compare_exchange_u32(&mut self, offset: usize, current: u32, new: u32) -> Result<bool> {
        self.checked(offset, U32_SIZE)?;

        self.guarded(|mapping| {
            mapping
                .compare_exchange_u32(offset, current, new)
                .map_err(read_only)
        })
    }

    fn swap_u32(&mut self, offset: usize, value: u32) -> Result<u32> {
        self.checked(offset, U32_SIZE)?;

        self.guarded(|mapping| mapping.swap_u32(offset, value).map_err(read_only))
    }

    fn fetch_sub_u32(&mut self, offset: usize, value: u32) -> Result<u32> {
        self.checked(offset, U32_SIZE)?;

        self.guarded(|mapping| mapping.fetch_sub_u32(offset, value).map_err(read_only))
    }
}

const MAX_BLOCKS: usize = 256;
const MAX_BLOCK_BYTES: usize = 64 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 256 * 1024 * 1024;

/// Blocks by mem id. Few blocks exist (activations, IO areas, buffer
/// metas), so a vector beats a map.
#[derive(Default)]
pub(super) struct MemoryBlocks {
    blocks: Vec<(u32, MappedBlock)>,
}

impl MemoryBlocks {
    /// Maps `fd` as block `mem_id` when it is a mappable memfd; other
    /// blocks (dmabufs, unmappable memory) are only closed. The mapping
    /// covers the whole file and is writable only when `flags` allow it.
    pub(super) fn map(
        &mut self,
        mem_id: u32,
        mem_type: u32,
        flags: u32,
        fd: OwnedFd,
    ) -> io::Result<()> {
        self.unmap(mem_id);

        if mem_type != data_type::MEM_FD || flags & mem::UNMAPPABLE != 0 {
            return Ok(());
        }

        if self.blocks.len() >= MAX_BLOCKS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "too many memory blocks",
            ));
        }

        let file = File::from(fd);
        let length = usize::try_from(file.metadata()?.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "memory block too large"))?;

        if length > MAX_BLOCK_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "memory block too large",
            ));
        }

        let mapped_bytes: usize = self.blocks.iter().map(|(_, b)| b.mapping.len()).sum();
        if mapped_bytes
            .checked_add(length)
            .is_none_or(|total| total > MAX_TOTAL_BYTES)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "memory blocks exceed size limit",
            ));
        }

        let mapping = if flags & mem::WRITABLE != 0 {
            SharedMapping::read_write(&file, length)?
        } else {
            SharedMapping::read_only(&file, length)?
        };

        self.blocks.push((
            mem_id,
            MappedBlock {
                mapping,
                truncated: AtomicBool::new(false),
            },
        ));

        Ok(())
    }

    /// Unmaps block `mem_id`; unknown ids are ignored.
    pub(super) fn unmap(&mut self, mem_id: u32) {
        self.blocks.retain(|(id, _)| *id != mem_id);
    }

    /// Mapped block `mem_id`.
    pub(super) fn block(&self, mem_id: u32) -> Option<&MappedBlock> {
        self.blocks
            .iter()
            .find(|(id, _)| *id == mem_id)
            .map(|(_, block)| block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_fd(len: u64) -> OwnedFd {
        let file = stilra_sys::fs::scratch_file(std::path::Path::new("/tmp")).unwrap();
        file.set_len(len).unwrap();
        OwnedFd::from(file)
    }

    #[test]
    fn map_rejects_oversized_block() {
        let mut blocks = MemoryBlocks::default();
        let fd = temp_fd(MAX_BLOCK_BYTES as u64 + 1);
        let err = blocks.map(1, data_type::MEM_FD, 0, fd).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(blocks.block(1).is_none());
    }

    #[test]
    fn map_rejects_excess_block_count() {
        let mut blocks = MemoryBlocks::default();
        for id in 0..MAX_BLOCKS as u32 {
            blocks.map(id, data_type::MEM_FD, 0, temp_fd(4096)).unwrap();
        }
        let err = blocks
            .map(MAX_BLOCKS as u32, data_type::MEM_FD, 0, temp_fd(4096))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn map_rejects_excess_total_bytes() {
        let mut blocks = MemoryBlocks::default();
        let count = MAX_TOTAL_BYTES / MAX_BLOCK_BYTES;
        for id in 0..count as u32 {
            blocks
                .map(id, data_type::MEM_FD, 0, temp_fd(MAX_BLOCK_BYTES as u64))
                .unwrap();
        }
        let err = blocks
            .map(count as u32, data_type::MEM_FD, 0, temp_fd(4096))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}

impl Memory for MemoryBlocks {
    type Region = MappedBlock;

    fn region(&mut self, mem_id: u32) -> Option<&mut MappedBlock> {
        self.blocks
            .iter_mut()
            .find(|(id, _)| *id == mem_id)
            .map(|(_, block)| block)
    }
}
