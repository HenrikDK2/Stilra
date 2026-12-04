//! Buffer list of client-node PortUseBuffers
//! (`client_node_demarshal_port_use_buffers` in
//! `src/modules/module-client-node/protocol-native.c`).
//!
//! Per buffer: Int mem_id, Int offset, Int size, Int n_metas, then
//! n_metas × (Id type, Int size), Int n_datas, then n_datas × (Id type,
//! Int data, Int flags, Int mapoffset, Int maxsize). The whole list is
//! validated when the message is decoded; the iterators then only
//! re-read checked fields.

use super::limits::{MAX_BUFFERS, MAX_DATAS, MAX_METAS};
use crate::pod::Fields;
use crate::{Error, Result};

/// One buffer the daemon placed in shared memory.
#[derive(Clone, Debug)]
pub struct Buffer<'a> {
    /// Memory block (from Core AddMem) holding the buffer skeleton.
    pub mem_id: u32,
    pub offset: u32,
    pub size: u32,
    pub metas: Metas<'a>,
    pub datas: Datas<'a>,
}

/// One meta area (`struct spa_meta` without its pointer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferMeta {
    /// [`crate::abi::meta`] type.
    pub meta_type: u32,
    pub size: u32,
}

/// One data plane (`struct spa_data` as sent on the wire).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataDesc {
    /// [`crate::abi::data_type`] value.
    pub data_type: u32,
    /// Mem id for `MemId` data, else an offset in the buffer's memory.
    pub data: u32,
    pub flags: u32,
    pub map_offset: u32,
    pub max_size: u32,
}

/// Validated buffers of a PortUseBuffers message.
#[derive(Clone, Debug)]
pub struct Buffers<'a> {
    items: Fields<'a>,
    remaining: usize,
}

/// Metas of one [`Buffer`].
#[derive(Clone, Debug)]
pub struct Metas<'a> {
    items: Fields<'a>,
    remaining: usize,
}

/// Datas of one [`Buffer`].
#[derive(Clone, Debug)]
pub struct Datas<'a> {
    items: Fields<'a>,
    remaining: usize,
}

impl<'a> Buffers<'a> {
    /// Reads the Int buffer count and validates every buffer after it.
    pub(crate) fn read(fields: &mut Fields<'a>) -> Result<Self> {
        let count = read_count(fields, MAX_BUFFERS)?;
        let items = fields.clone();

        for _ in 0..count {
            read_buffer(fields)?;
        }

        Ok(Self {
            items,
            remaining: count,
        })
    }
}

impl<'a> Iterator for Buffers<'a> {
    type Item = Buffer<'a>;

    fn next(&mut self) -> Option<Buffer<'a>> {
        self.remaining = self.remaining.checked_sub(1)?;

        read_buffer(&mut self.items).ok()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for Buffers<'_> {}

impl Iterator for Metas<'_> {
    type Item = BufferMeta;

    fn next(&mut self) -> Option<BufferMeta> {
        self.remaining = self.remaining.checked_sub(1)?;

        read_meta(&mut self.items).ok()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for Metas<'_> {}

impl Iterator for Datas<'_> {
    type Item = DataDesc;

    fn next(&mut self) -> Option<DataDesc> {
        self.remaining = self.remaining.checked_sub(1)?;

        read_data(&mut self.items).ok()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for Datas<'_> {}

/// Reads one buffer, checking every meta and data field.
fn read_buffer<'a>(fields: &mut Fields<'a>) -> Result<Buffer<'a>> {
    let mem_id = read_u32(fields)?;
    let offset = read_u32(fields)?;
    let size = read_u32(fields)?;

    let meta_count = read_count(fields, MAX_METAS)?;
    let metas = Metas {
        items: fields.clone(),
        remaining: meta_count,
    };

    for _ in 0..meta_count {
        read_meta(fields)?;
    }

    let data_count = read_count(fields, MAX_DATAS)?;
    let datas = Datas {
        items: fields.clone(),
        remaining: data_count,
    };

    for _ in 0..data_count {
        read_data(fields)?;
    }

    Ok(Buffer {
        mem_id,
        offset,
        size,
        metas,
        datas,
    })
}

fn read_meta(fields: &mut Fields<'_>) -> Result<BufferMeta> {
    Ok(BufferMeta {
        meta_type: fields.next_id()?,
        size: read_u32(fields)?,
    })
}

fn read_data(fields: &mut Fields<'_>) -> Result<DataDesc> {
    Ok(DataDesc {
        data_type: fields.next_id()?,
        data: read_u32(fields)?,
        flags: read_u32(fields)?,
        map_offset: read_u32(fields)?,
        max_size: read_u32(fields)?,
    })
}

/// Int count, at most `limit`; larger counts fail with
/// [`Error::TooLarge`] before any entry is read.
fn read_count(fields: &mut Fields<'_>, limit: usize) -> Result<usize> {
    let count = fields.next_int()?;
    let count = usize::try_from(count).map_err(|_| Error::Malformed("negative count"))?;

    if count > limit {
        return Err(Error::TooLarge);
    }

    Ok(count)
}

fn read_u32(fields: &mut Fields<'_>) -> Result<u32> {
    Ok(fields.next_int()? as u32)
}
