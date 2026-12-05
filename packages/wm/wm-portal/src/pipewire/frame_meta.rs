//! Per-frame buffer metadata: header, crop, damage and the plane 0
//! chunk, written into the graph buffer's meta block. Stack scratch
//! only, no allocation.

use stilra_pipewire::abi::{chunk, meta};
use stilra_pipewire::meta::{self as writers, Chunk, HeaderMeta};
use stilra_pipewire::node::MetaArea;
use stilra_pipewire::{Error, Result};

use super::FrameMeta;
use super::link::NodeLink;
use super::memory::MappedBlock;

/// Scratch bytes per meta area: 32 damage regions. Larger damage areas
/// are filled up to this size; the end marker stops readers there.
const SCRATCH_SIZE: usize = 32 * meta::REGION_SIZE;

/// The plane whose chunk carries the frame's valid bytes.
const DATA_PLANE: usize = 0;

impl NodeLink {
    /// Writes `frame`'s metadata into graph buffer `buffer_id`, using the
    /// offsets of [`stilra_pipewire::node::ClientNode::buffer_layout`].
    /// Metas the consumer did not negotiate are skipped.
    pub(crate) fn write_frame(&mut self, buffer_id: u32, frame: &FrameMeta<'_>) -> Result<()> {
        let layout = *self
            .node
            .buffer_layout(buffer_id)
            .ok_or(Error::State("buffer not negotiated"))?;
        let block = self
            .memory
            .block(layout.mem_id)
            .ok_or(Error::State("buffer memory not mapped"))?;

        let mut scratch = [0u8; SCRATCH_SIZE];

        if let Some(area) = layout.header {
            let header = HeaderMeta {
                flags: if frame.corrupted {
                    meta::HEADER_FLAG_CORRUPTED
                } else {
                    0
                },
                offset: 0,
                pts: i64::try_from(frame.pts_ns).unwrap_or(i64::MAX),
                dts_offset: 0,
                seq: frame.seq,
            };

            write_area(block, area, &mut scratch, |bytes| {
                writers::write_header(bytes, &header)
            })?;
        }

        if let Some(area) = layout.crop {
            write_area(block, area, &mut scratch, |bytes| {
                writers::write_crop(bytes, frame.crop)
            })?;
        }

        if let Some(area) = layout.damage {
            write_area(block, area, &mut scratch, |bytes| {
                writers::write_damage(bytes, frame.damage).map(|_| ())
            })?;
        }

        let chunk_offset = layout
            .chunk(DATA_PLANE)
            .ok_or(Error::State("buffer has no data plane"))?;
        let chunk_area = MetaArea {
            offset: chunk_offset,
            size: chunk::SIZE,
        };

        let value = Chunk {
            offset: frame.chunk_offset,
            size: frame.chunk_size,
            stride: frame.stride,
            flags: if frame.corrupted {
                chunk::FLAG_CORRUPTED as i32
            } else {
                0
            },
        };

        write_area(block, chunk_area, &mut scratch, |bytes| {
            writers::write_chunk(bytes, &value)
        })
    }
}

/// Fills up to [`SCRATCH_SIZE`] bytes of `area` through `fill` in
/// zeroed scratch, then copies them into the block.
fn write_area(
    block: &MappedBlock,
    area: MetaArea,
    scratch: &mut [u8; SCRATCH_SIZE],
    fill: impl FnOnce(&mut [u8]) -> Result<()>,
) -> Result<()> {
    let bytes = &mut scratch[..area.size.min(SCRATCH_SIZE)];

    bytes.fill(0);
    fill(bytes)?;

    block.write_bytes(area.offset, bytes)
}
