//! Core, Client and Registry events
//! (`src/modules/module-protocol-native/protocol-native.c`).

use super::limits::MAX_PERMISSIONS;
use super::opcode::{client_event, core_event, registry_event};
use super::reader::Reader;
use crate::pod::{Dict, Fields};
use crate::{Error, Result};

/// Core info (`struct pw_core_info`, `src/pipewire/core.h`).
#[derive(Clone, Debug)]
pub struct CoreInfo<'a> {
    pub id: u32,
    /// Random cookie identifying this daemon instance.
    pub cookie: u32,
    pub user_name: &'a str,
    pub host_name: &'a str,
    /// Daemon library version, for example "1.6.11".
    pub version: &'a str,
    pub name: &'a str,
    /// `PW_CORE_CHANGE_MASK_*` bits.
    pub change_mask: u64,
    pub props: Dict<'a>,
}

/// Events on the core object.
#[derive(Clone, Debug)]
pub enum CoreEvent<'a> {
    Info(CoreInfo<'a>),
    /// Answer to Sync; `seq` echoes the value from [`super::Sent::done_seq`].
    Done {
        id: u32,
        seq: i32,
    },
    /// Liveness check; answer with Pong carrying `id` and `seq`.
    Ping {
        id: u32,
        seq: i32,
    },
    /// Error on object `id`; `res` is a negative errno.
    Error {
        id: u32,
        seq: i32,
        res: i32,
        message: &'a str,
    },
    /// The daemon dropped object `id`; the id may be reused.
    RemoveId {
        id: u32,
    },
    /// Proxy `id` is bound to global `global_id`.
    BoundId {
        id: u32,
        global_id: u32,
    },
    /// Memory block `id` shared with fd `fd_index` of this message.
    /// `mem_type` is a [`crate::abi::data_type`] value, `flags` are
    /// [`super::flags::mem`] bits.
    AddMem {
        id: u32,
        mem_type: u32,
        fd_index: usize,
        flags: u32,
    },
    RemoveMem {
        id: u32,
    },
    /// Like `BoundId`, with the global's properties.
    BoundProps {
        id: u32,
        global_id: u32,
        props: Dict<'a>,
    },
}

/// Events on the client object.
#[derive(Clone, Debug)]
pub enum ClientEvent<'a> {
    Info {
        id: u32,
        change_mask: u64,
        props: Dict<'a>,
    },
    /// Permissions starting at entry `index`.
    Permissions {
        index: u32,
        permissions: Permissions<'a>,
    },
}

/// Events on a registry object.
#[derive(Clone, Debug)]
pub enum RegistryEvent<'a> {
    /// A global appeared. `permissions` are `PW_PERM_*` bits.
    Global {
        id: u32,
        permissions: u32,
        interface_type: &'a str,
        version: u32,
        props: Dict<'a>,
    },
    GlobalRemove {
        id: u32,
    },
}

/// One permission entry (`struct pw_permission`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permission {
    pub id: u32,
    pub permissions: u32,
}

/// Validated permission entries borrowed from a message.
#[derive(Clone, Debug)]
pub struct Permissions<'a> {
    items: Fields<'a>,
    remaining: usize,
}

impl Iterator for Permissions<'_> {
    type Item = Permission;

    fn next(&mut self) -> Option<Permission> {
        self.remaining = self.remaining.checked_sub(1)?;

        read_permission(&mut self.items).ok()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for Permissions<'_> {}

pub(crate) fn decode_core<'a>(
    opcode: u8,
    reader: &mut Reader<'a>,
) -> Result<Option<CoreEvent<'a>>> {
    let event = match opcode {
        core_event::INFO => CoreEvent::Info(read_core_info(reader)?),
        core_event::DONE => CoreEvent::Done {
            id: reader.u32()?,
            seq: reader.int()?,
        },
        core_event::PING => CoreEvent::Ping {
            id: reader.u32()?,
            seq: reader.int()?,
        },
        core_event::ERROR => CoreEvent::Error {
            id: reader.u32()?,
            seq: reader.int()?,
            res: reader.int()?,
            message: reader.text()?,
        },
        core_event::REMOVE_ID => CoreEvent::RemoveId { id: reader.u32()? },
        core_event::BOUND_ID => CoreEvent::BoundId {
            id: reader.u32()?,
            global_id: reader.u32()?,
        },
        core_event::ADD_MEM => CoreEvent::AddMem {
            id: reader.u32()?,
            mem_type: reader.id()?,
            fd_index: reader.fd()?,
            flags: reader.u32()?,
        },
        core_event::REMOVE_MEM => CoreEvent::RemoveMem { id: reader.u32()? },
        core_event::BOUND_PROPS => CoreEvent::BoundProps {
            id: reader.u32()?,
            global_id: reader.u32()?,
            props: reader.dict_struct()?,
        },
        _ => return Ok(None),
    };

    Ok(Some(event))
}

fn read_core_info<'a>(reader: &mut Reader<'a>) -> Result<CoreInfo<'a>> {
    Ok(CoreInfo {
        id: reader.u32()?,
        cookie: reader.u32()?,
        user_name: reader.text()?,
        host_name: reader.text()?,
        version: reader.text()?,
        name: reader.text()?,
        change_mask: reader.u64()?,
        props: reader.dict_struct()?,
    })
}

pub(crate) fn decode_client<'a>(
    opcode: u8,
    reader: &mut Reader<'a>,
) -> Result<Option<ClientEvent<'a>>> {
    let event = match opcode {
        client_event::INFO => ClientEvent::Info {
            id: reader.u32()?,
            change_mask: reader.u64()?,
            props: reader.dict_struct()?,
        },
        client_event::PERMISSIONS => ClientEvent::Permissions {
            index: reader.u32()?,
            permissions: read_permissions(reader.fields().next_struct()?)?,
        },
        _ => return Ok(None),
    };

    Ok(Some(event))
}

/// Reads `parse_permissions_struct`: Int count, then Int id / Int
/// permissions pairs, all validated up front.
fn read_permissions(mut fields: Fields<'_>) -> Result<Permissions<'_>> {
    let count = fields.next_int()?;
    let count =
        usize::try_from(count).map_err(|_| Error::Malformed("negative permission count"))?;

    if count > MAX_PERMISSIONS {
        return Err(Error::TooLarge);
    }

    let items = fields.clone();

    for _ in 0..count {
        read_permission(&mut fields)?;
    }

    Ok(Permissions {
        items,
        remaining: count,
    })
}

fn read_permission(fields: &mut Fields<'_>) -> Result<Permission> {
    Ok(Permission {
        id: fields.next_int()? as u32,
        permissions: fields.next_int()? as u32,
    })
}

pub(crate) fn decode_registry<'a>(
    opcode: u8,
    reader: &mut Reader<'a>,
) -> Result<Option<RegistryEvent<'a>>> {
    let event = match opcode {
        registry_event::GLOBAL => RegistryEvent::Global {
            id: reader.u32()?,
            permissions: reader.u32()?,
            interface_type: reader.text()?,
            version: reader.u32()?,
            props: reader.dict_struct()?,
        },
        registry_event::GLOBAL_REMOVE => RegistryEvent::GlobalRemove { id: reader.u32()? },
        _ => return Ok(None),
    };

    Ok(Some(event))
}
