//! Core handshake, version gate and node registration
//! (`src/modules/module-protocol-native/protocol-native.c`,
//! `src/pipewire/impl-core.c`, `pw_impl_client_node_registered` in
//! `src/modules/module-client-node/client-node.c`).

use super::{ClientNode, Event, NODE_ID, Outbox, Phase, REGISTRY_ID};
use crate::pod::Dict;
use crate::protocol::{CLIENT_NODE_FACTORY, ClientMessage, CoreEvent, CoreInfo, Interface};
use crate::protocol::{CORE_ID, RegistryEvent};
use crate::{Error, Result};

/// PipeWire library version the ABI is pinned to: major and minor of
/// CoreInfo `version` (`1.6.11`, see [`crate::abi`]). Any patch release
/// passes; the activation layout is checked separately.
pub const PINNED_CORE_MAJOR: u32 = 1;

pub const PINNED_CORE_MINOR: u32 = 6;

/// Type names and property keys from `src/pipewire/core.h`,
/// `src/pipewire/keys.h`.
const FACTORY_INTERFACE: &str = "PipeWire:Interface:Factory";

const NODE_INTERFACE: &str = "PipeWire:Interface:Node";

const KEY_FACTORY_NAME: &str = "factory.name";

const KEY_FACTORY_TYPE_VERSION: &str = "factory.type.version";

const KEY_NODE_NAME: &str = "node.name";

const KEY_OBJECT_SERIAL: &str = "object.serial";

/// Facts the version gate collects before the node is created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Gate {
    /// [`crate::protocol::Sent::done_seq`] of the handshake Sync.
    sync_seq: i32,
    core_checked: bool,
    factory_checked: bool,
}

/// What the daemon told about the node's global.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Binding {
    /// Global id from BoundId/BoundProps.
    global_id: Option<u32>,
    /// Last registry Node global named like this node: id and serial.
    seen: Option<(u32, u64)>,
    reported: bool,
}

impl ClientNode {
    /// Hello, UpdateProperties, GetRegistry, then a Sync that ends the
    /// handshake once its Done arrives.
    pub(super) fn start_handshake(&mut self, outbox: &mut Outbox) -> Result<()> {
        let client_props = self.settings.client_props.clone();
        let props: Vec<(&str, &str)> = client_props
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();

        let hello = ClientMessage::Hello {
            version: Interface::Core.version(),
        };

        let registry = ClientMessage::GetRegistry {
            version: Interface::Registry.version(),
            new_id: REGISTRY_ID,
        };

        self.send(outbox, &hello)?;
        self.send(outbox, &ClientMessage::UpdateProperties { props: &props })?;
        self.send(outbox, &registry)?;

        let sync = self
            .encoder
            .encode(&mut outbox.bytes, &ClientMessage::Sync { id: CORE_ID })?;

        self.phase = Phase::Handshake(Gate {
            sync_seq: sync.done_seq(),
            core_checked: false,
            factory_checked: false,
        });

        Ok(())
    }

    pub(super) fn on_core(&mut self, event: CoreEvent<'_>, outbox: &mut Outbox) -> Result<()> {
        match event {
            CoreEvent::Info(info) => self.on_core_info(&info),
            CoreEvent::Done { id, seq } => self.on_done(id, seq, outbox),
            CoreEvent::Ping { id, seq } => self.send(outbox, &ClientMessage::Pong { id, seq }),
            CoreEvent::Error {
                id, res, message, ..
            } => Err(Error::Remote {
                id,
                res,
                message: message.to_string(),
            }),
            CoreEvent::RemoveId { id } if id == NODE_ID && self.phase == Phase::Node => {
                Err(Error::State("node removed by daemon"))
            }
            CoreEvent::RemoveId { .. } => Ok(()),
            CoreEvent::BoundId { id, global_id } | CoreEvent::BoundProps { id, global_id, .. } => {
                self.on_bound(id, global_id)
            }
            CoreEvent::AddMem {
                id,
                mem_type,
                fd_index,
                flags,
            } => self.on_add_mem(id, mem_type, fd_index, flags),
            CoreEvent::RemoveMem { id } => {
                self.on_remove_mem(id);
                Ok(())
            }
        }
    }

    pub(super) fn on_registry(&mut self, event: RegistryEvent<'_>) -> Result<()> {
        match event {
            RegistryEvent::Global {
                id,
                interface_type,
                props,
                ..
            } => self.on_global(id, interface_type, &props),
            RegistryEvent::GlobalRemove { id } if Some(id) == self.binding.global_id => {
                Err(Error::State("node global removed"))
            }
            RegistryEvent::GlobalRemove { .. } => Ok(()),
        }
    }

    /// Gate: the daemon's major.minor must be the pinned one.
    fn on_core_info(&mut self, info: &CoreInfo<'_>) -> Result<()> {
        let expected = encode_version(PINNED_CORE_MAJOR, PINNED_CORE_MINOR);
        let found = parse_version(info.version).unwrap_or(0);

        if found != expected {
            return Err(Error::VersionMismatch {
                what: "PipeWire core version (major * 100 + minor)",
                expected,
                found,
            });
        }

        if let Phase::Handshake(gate) = &mut self.phase {
            gate.core_checked = true;
        }

        Ok(())
    }

    /// The handshake Sync completed: create the node if the gate passed.
    fn on_done(&mut self, id: u32, seq: i32, outbox: &mut Outbox) -> Result<()> {
        let Phase::Handshake(gate) = self.phase else {
            return Ok(());
        };

        if id != CORE_ID || seq != gate.sync_seq {
            return Ok(());
        }

        if !gate.core_checked {
            return Err(Error::State("no core info before handshake sync"));
        }

        if !gate.factory_checked {
            return Err(Error::State("client-node factory missing"));
        }

        self.phase = Phase::Node;

        self.create_node(outbox)
    }

    fn on_bound(&mut self, id: u32, global_id: u32) -> Result<()> {
        if id == NODE_ID {
            self.binding.global_id = Some(global_id);
            self.report_binding();
        }

        Ok(())
    }

    fn on_global(&mut self, id: u32, interface_type: &str, props: &Dict<'_>) -> Result<()> {
        let is_factory = interface_type == FACTORY_INTERFACE
            && props.get(KEY_FACTORY_NAME) == Some(CLIENT_NODE_FACTORY);

        if is_factory {
            return self.check_factory(props);
        }

        let is_own_node = interface_type == NODE_INTERFACE
            && props.get(KEY_NODE_NAME) == Some(self.settings.node_name.as_str());

        if is_own_node {
            let serial = props
                .get(KEY_OBJECT_SERIAL)
                .and_then(|serial| serial.parse::<u64>().ok())
                .ok_or(Error::Malformed("node global without object.serial"))?;

            self.binding.seen = Some((id, serial));
            self.report_binding();
        }

        Ok(())
    }

    /// Gate: the `client-node` factory must create interface version 6.
    fn check_factory(&mut self, props: &Dict<'_>) -> Result<()> {
        let expected = Interface::ClientNode.version();
        let found = props
            .get(KEY_FACTORY_TYPE_VERSION)
            .and_then(|version| version.parse::<u32>().ok())
            .unwrap_or(0);

        if found != expected {
            return Err(Error::VersionMismatch {
                what: "client-node interface version",
                expected,
                found,
            });
        }

        if let Phase::Handshake(gate) = &mut self.phase {
            gate.factory_checked = true;
        }

        Ok(())
    }

    /// Reports the node once both its bound id and its registry global
    /// are known, in either order.
    fn report_binding(&mut self) {
        let Binding {
            global_id: Some(global_id),
            seen: Some((seen_id, serial)),
            reported: false,
        } = self.binding
        else {
            return;
        };

        if global_id == seen_id {
            self.binding.reported = true;
            self.emit(Event::NodeBound { global_id, serial });
        }
    }
}

/// `major * 100 + minor`, the form version mismatches report.
fn encode_version(major: u32, minor: u32) -> u32 {
    major.saturating_mul(100).saturating_add(minor)
}

/// Major and minor of a `major.minor.patch` version string.
fn parse_version(version: &str) -> Option<u32> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;

    if minor >= 100 {
        return None;
    }

    Some(encode_version(major, minor))
}
