//! Client-node v6 method payloads
//! (`client_node_marshal_*` in
//! `src/modules/module-client-node/protocol-native.c`).

use super::encode::{ClientMessage, Props};
use super::flags::{node_change, port_change};
use super::limits::MAX_PARAM_INFO;
use crate::frame::MAX_FDS;
use crate::pod::{Builder, Fraction, Pod};
use crate::{Error, Result};

/// Node info sent with Update (`struct spa_node_info`,
/// `spa/include/spa/node/node.h`).
///
/// Like libpipewire, only the FLAGS, PROPS and PARAMS change bits are
/// sent; props and params are written only when their bit is set.
#[derive(Clone, Copy, Debug)]
pub struct NodeInfo<'a> {
    pub max_input_ports: u32,
    pub max_output_ports: u32,
    /// [`super::flags::node_change`] bits.
    pub change_mask: u64,
    /// [`super::flags::node_flag`] bits.
    pub flags: u64,
    pub props: Props<'a>,
    pub params: &'a [ParamInfo],
}

/// Port info sent with PortUpdate (`struct spa_port_info`,
/// `spa/include/spa/node/node.h`).
///
/// Like libpipewire, props and params are written whatever the change
/// mask says; the mask keeps only FLAGS, RATE, PROPS and PARAMS.
#[derive(Clone, Copy, Debug)]
pub struct PortInfo<'a> {
    /// [`super::flags::port_change`] bits.
    pub change_mask: u64,
    /// [`super::flags::port_flag`] bits.
    pub flags: u64,
    pub rate: Fraction,
    pub props: Props<'a>,
    pub params: &'a [ParamInfo],
}

/// Param availability (`struct spa_param_info`,
/// `spa/include/spa/param/param.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamInfo {
    /// [`crate::pod::ids::param`] id.
    pub id: u32,
    /// [`crate::pod::ids::param_info`] bits.
    pub flags: u32,
}

/// One plane of a producer-allocated buffer in PortBuffers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferData {
    /// [`crate::abi::data_type`] value (MemFd or DmaBuf).
    pub data_type: u32,
    /// Index of the plane's fd among the fds attached to the message.
    pub fd_index: u32,
    pub flags: u32,
    pub map_offset: u32,
    pub max_size: u32,
}

/// Writes the fields of a client-node method into the open payload
/// Struct; returns the fds the message carries.
pub(crate) fn write(builder: &mut Builder<'_>, message: &ClientMessage<'_>) -> Result<u32> {
    match *message {
        ClientMessage::GetNode {
            version, new_id, ..
        } => {
            builder.int(version as i32);
            builder.int(new_id as i32);
        }
        ClientMessage::NodeUpdate {
            change_mask,
            params,
            info,
            ..
        } => {
            builder.int(change_mask as i32);
            write_params(builder, params)?;
            write_node_info(builder, info)?;
        }
        ClientMessage::PortUpdate {
            direction,
            port_id,
            change_mask,
            params,
            info,
            ..
        } => {
            builder.int(direction.raw() as i32);
            builder.int(port_id as i32);
            builder.int(change_mask as i32);
            write_params(builder, params)?;
            write_port_info(builder, info)?;
        }
        ClientMessage::SetActive { active, .. } => builder.bool(active),
        ClientMessage::NodeEvent { event, .. } => builder.pod(event),
        ClientMessage::PortBuffers {
            direction,
            port_id,
            mix_id,
            buffers,
            ..
        } => {
            builder.int(direction.raw() as i32);
            builder.int(port_id as i32);
            builder.int(mix_id as i32);
            return write_buffers(builder, buffers);
        }
        _ => return Err(Error::State("not a client-node method")),
    }

    Ok(0)
}

/// Int count, then each param pod verbatim.
fn write_params(builder: &mut Builder<'_>, params: &[Pod<'_>]) -> Result<()> {
    builder.int(count(params.len())?);

    for param in params {
        builder.pod(*param);
    }

    Ok(())
}

fn write_node_info(builder: &mut Builder<'_>, info: Option<&NodeInfo<'_>>) -> Result<()> {
    let Some(info) = info else {
        builder.none();
        return Ok(());
    };

    let change_mask =
        info.change_mask & (node_change::FLAGS | node_change::PROPS | node_change::PARAMS);
    let props: Props<'_> = if change_mask & node_change::PROPS != 0 {
        info.props
    } else {
        &[]
    };

    let params: &[ParamInfo] = if change_mask & node_change::PARAMS != 0 {
        info.params
    } else {
        &[]
    };

    let frame = builder.push_struct();
    builder.int(info.max_input_ports as i32);
    builder.int(info.max_output_ports as i32);
    builder.long(change_mask as i64);
    builder.long(info.flags as i64);
    builder.dict_fields(props.iter().copied());
    write_param_infos(builder, params)?;
    builder.pop(frame);

    Ok(())
}

fn write_port_info(builder: &mut Builder<'_>, info: Option<&PortInfo<'_>>) -> Result<()> {
    let Some(info) = info else {
        builder.none();
        return Ok(());
    };

    let change_mask = info.change_mask
        & (port_change::FLAGS | port_change::RATE | port_change::PROPS | port_change::PARAMS);

    let frame = builder.push_struct();
    builder.long(change_mask as i64);
    builder.long(info.flags as i64);
    builder.int(info.rate.num as i32);
    builder.int(info.rate.denom as i32);
    builder.dict_fields(info.props.iter().copied());
    write_param_infos(builder, info.params)?;
    builder.pop(frame);

    Ok(())
}

/// Int count, then Id / Int flags per param; at most
/// [`MAX_PARAM_INFO`], the daemon's limit.
fn write_param_infos(builder: &mut Builder<'_>, params: &[ParamInfo]) -> Result<()> {
    if params.len() > MAX_PARAM_INFO {
        return Err(Error::TooLarge);
    }

    builder.int(count(params.len())?);

    for param in params {
        builder.id(param.id);
        builder.int(param.flags as i32);
    }

    Ok(())
}

/// Int n_buffers, then per buffer Int n_datas and per data Id type,
/// Fd index, Int flags, Int mapoffset, Int maxsize. Returns the fds the
/// message carries: one past the highest fd index.
fn write_buffers(builder: &mut Builder<'_>, buffers: &[&[BufferData]]) -> Result<u32> {
    let mut n_fds = 0u32;

    builder.int(count(buffers.len())?);

    for planes in buffers {
        builder.int(count(planes.len())?);

        for plane in *planes {
            if plane.fd_index as usize >= MAX_FDS {
                return Err(Error::TooLarge);
            }

            n_fds = n_fds.max(plane.fd_index + 1);
            builder.id(plane.data_type);
            builder.fd(i64::from(plane.fd_index));
            builder.int(plane.flags as i32);
            builder.int(plane.map_offset as i32);
            builder.int(plane.max_size as i32);
        }
    }

    Ok(n_fds)
}

fn count(len: usize) -> Result<i32> {
    i32::try_from(len).map_err(|_| Error::TooLarge)
}
