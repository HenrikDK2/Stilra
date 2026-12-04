//! Core handshake, version gate and node registration
//! (`src/modules/module-protocol-native/protocol-native.c`,
//! `src/pipewire/impl-core.c`, `pw_resource_set_bound_id` in
//! `src/pipewire/resource.c`).
//!
//! No registry: the core BoundProps event for the node carries its
//! global id and the global's properties, `object.serial` included.

use super::{ClientNode, Event, NODE_ID, Outbox};
use crate::abi::PIPEWIRE_VERSION;
use crate::pod::Dict;
use crate::protocol::{ClientMessage, CoreEvent, CoreInfo, Interface};
use crate::{Error, Result};

/// Global property key from `src/pipewire/keys.h`.
const KEY_OBJECT_SERIAL: &str = "object.serial";

/// What the daemon told about the connection and the node's global.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Handshake {
    /// Core Info passed the version gate.
    pub core_checked: bool,
    /// Global id from BoundProps, once [`Event::NodeBound`] went out.
    pub global_id: Option<u32>,
}

impl ClientNode {
    /// Hello, UpdateProperties, then the node: CreateObject, Update and
    /// PortUpdate. The daemon answers Hello with Core Info first.
    pub(super) fn start_handshake(&mut self, outbox: &mut Outbox) -> Result<()> {
        let client_props = self.settings.client_props.clone();
        let props: Vec<(&str, &str)> = client_props
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();

        let hello = ClientMessage::Hello {
            version: Interface::Core.version(),
        };

        self.send(outbox, &hello)?;
        self.send(outbox, &ClientMessage::UpdateProperties { props: &props })?;

        self.create_node(outbox)
    }

    pub(super) fn on_core(&mut self, event: CoreEvent<'_>, outbox: &mut Outbox) -> Result<()> {
        match event {
            CoreEvent::Info(info) => self.on_core_info(&info),
            CoreEvent::Done { .. } => Ok(()),
            CoreEvent::Ping { id, seq } => self.send(outbox, &ClientMessage::Pong { id, seq }),
            CoreEvent::Error {
                id, res, message, ..
            } => Err(Error::Remote {
                id,
                res,
                message: message.to_string(),
            }),
            CoreEvent::RemoveId { id } if id == NODE_ID => {
                Err(Error::State("node removed by daemon"))
            }
            CoreEvent::RemoveId { .. } => Ok(()),
            // Core v4 daemons send BoundProps instead; BoundId has no
            // serial to report.
            CoreEvent::BoundId { .. } => Ok(()),
            CoreEvent::BoundProps {
                id,
                global_id,
                props,
            } => self.on_bound_props(id, global_id, &props),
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

    /// The daemon's global id of this node, once bound.
    pub fn global_id(&self) -> Option<u32> {
        self.handshake.global_id
    }

    /// Requires the Core Info version gate to have passed.
    pub(super) fn require_core_checked(&self) -> Result<()> {
        if !self.handshake.core_checked {
            return Err(Error::State("no core info before transport"));
        }

        Ok(())
    }

    /// Gate: the daemon's version string must equal the pinned release.
    fn on_core_info(&mut self, info: &CoreInfo<'_>) -> Result<()> {
        if info.version != PIPEWIRE_VERSION {
            return Err(Error::VersionMismatch {
                what: "PipeWire core version (major * 10000 + minor * 100 + patch)",
                expected: parse_version(PIPEWIRE_VERSION).unwrap_or(0),
                found: parse_version(info.version).unwrap_or(0),
            });
        }

        self.handshake.core_checked = true;

        Ok(())
    }

    /// Reports the node with its global id and `object.serial`, once.
    fn on_bound_props(&mut self, id: u32, global_id: u32, props: &Dict<'_>) -> Result<()> {
        if id != NODE_ID {
            return Ok(());
        }

        if self.handshake.global_id.is_some() {
            return Err(Error::State("node bound twice"));
        }

        let serial = props
            .get(KEY_OBJECT_SERIAL)
            .and_then(|serial| serial.parse::<u64>().ok())
            .ok_or(Error::Malformed("node bound without object.serial"))?;

        self.handshake.global_id = Some(global_id);
        self.emit(Event::NodeBound { global_id, serial });

        Ok(())
    }
}

/// `major * 10000 + minor * 100 + patch` of a `major.minor.patch`
/// version string, the form version mismatches report.
fn parse_version(version: &str) -> Option<u32> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = parts.next()?.parse::<u32>().ok()?;

    if parts.next().is_some() || minor >= 100 || patch >= 100 {
        return None;
    }

    major.checked_mul(10_000)?.checked_add(minor * 100 + patch)
}
