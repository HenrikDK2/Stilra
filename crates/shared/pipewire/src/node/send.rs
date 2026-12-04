//! Outgoing client-node messages: node creation, Update, PortUpdate,
//! SetActive and error replies (`add_node_update`, `add_port_update` and
//! `pw_proxy_error` in `src/modules/module-client-node/remote-node.c`).

use super::params::{FormatState, port_params};
use super::{ClientNode, NODE_ID, Outbox};
use crate::Result;
use crate::pod::Fraction;
use crate::pod::ids::{param, param_info};
use crate::protocol::flags::{
    node_change, node_flag, node_update, port_change, port_flag, port_update,
};

use crate::protocol::{
    CLIENT_NODE_FACTORY, ClientMessage, Direction, Interface, NodeInfo, ParamInfo, PortInfo,
};

/// The node's single output port.
pub(super) const PORT_ID: u32 = 0;

/// Negative errno values sent in Core Error replies
/// (`/usr/include/asm-generic/errno-base.h`, `errno.h`).
pub(super) mod errno {
    pub const EINVAL: i32 = -22;
    pub const ENOSPC: i32 = -28;
    pub const ENOTSUP: i32 = -95;
}

impl ClientNode {
    /// Encodes one message into the outbox.
    pub(super) fn send(&mut self, outbox: &mut Outbox, message: &ClientMessage<'_>) -> Result<()> {
        self.encoder.encode(&mut outbox.bytes, message)?;
        Ok(())
    }

    /// CreateObject of the client node, then its Update and PortUpdate.
    pub(super) fn create_node(&mut self, outbox: &mut Outbox) -> Result<()> {
        let name = self.settings.node_name.clone();
        let description = self.settings.node_description.clone();
        let props = node_props(&name, &description);

        let create = ClientMessage::CreateObject {
            factory_name: CLIENT_NODE_FACTORY,
            interface_type: Interface::ClientNode.type_name(),
            version: Interface::ClientNode.version(),
            props: &props,
            new_id: NODE_ID,
        };

        let info = NodeInfo {
            max_input_ports: 0,
            max_output_ports: 1,
            change_mask: node_change::FLAGS | node_change::PROPS | node_change::PARAMS,
            flags: node_flag::RT,
            props: &props,
            params: &[],
        };

        let update = ClientMessage::NodeUpdate {
            node: NODE_ID,
            change_mask: node_update::PARAMS | node_update::INFO,
            params: &[],
            info: Some(&info),
        };

        self.send(outbox, &create)?;
        self.node_created = true;
        self.send(outbox, &update)?;

        self.announce(outbox)
    }

    /// PortUpdate with every port param for the current negotiation state.
    /// Toggles each param's serial bit so the daemon re-reads them, as
    /// `pw_stream` does.
    pub(super) fn announce(&mut self, outbox: &mut Outbox) -> Result<()> {
        let mut scratch = Vec::new();
        let pods = port_params(&self.settings, &self.format, &mut scratch)?;

        self.param_serial = !self.param_serial;

        let serial = if self.param_serial {
            param_info::SERIAL
        } else {
            0
        };

        let negotiated = matches!(self.format, FormatState::Negotiated(_));
        let after_format = if negotiated { param_info::READ } else { 0 };

        let infos = [
            info(param::ENUM_FORMAT, param_info::READ | serial),
            info(param::META, after_format | serial),
            info(param::IO, param_info::READ | serial),
            info(param::FORMAT, param_info::WRITE | after_format | serial),
            info(param::BUFFERS, after_format | serial),
        ];

        let port_info = PortInfo {
            change_mask: port_change::FLAGS | port_change::PROPS | port_change::PARAMS,
            flags: port_flag::CAN_ALLOC_BUFFERS,
            rate: Fraction { num: 0, denom: 1 },
            props: &[],
            params: &infos,
        };

        let message = ClientMessage::PortUpdate {
            node: NODE_ID,
            direction: Direction::Output,
            port_id: PORT_ID,
            change_mask: port_update::PARAMS | port_update::INFO,
            params: &pods,
            info: Some(&port_info),
        };

        self.encoder.encode(&mut outbox.bytes, &message)?;

        Ok(())
    }

    /// SetActive, once the transport is known.
    pub(super) fn send_active(&mut self, outbox: &mut Outbox) -> Result<()> {
        let active = self.want_active;

        self.send(
            outbox,
            &ClientMessage::SetActive {
                node: NODE_ID,
                active,
            },
        )
    }

    /// Refuses a request the way libpipewire does: a Core Error naming
    /// the node and the sequence number of the refused message. The node
    /// stays usable.
    pub(super) fn refuse(
        &mut self,
        outbox: &mut Outbox,
        seq: u32,
        res: i32,
        message: &str,
    ) -> Result<()> {
        let error = ClientMessage::Error {
            id: NODE_ID,
            seq: seq as i32,
            res,
            message,
        };

        self.send(outbox, &error)
    }
}

/// Properties of the node: a driving video source that never moves to
/// another sink.
fn node_props<'a>(name: &'a str, description: &'a str) -> [(&'a str, &'a str); 5] {
    [
        ("media.class", "Video/Source"),
        ("node.name", name),
        ("node.description", description),
        ("node.driver", "true"),
        ("node.dont-reconnect", "true"),
    ]
}

fn info(id: u32, flags: u32) -> ParamInfo {
    ParamInfo { id, flags }
}
