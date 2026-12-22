use super::{Bluetooth, Pending, unavailable};
use std::io;
use stilra_dbus::{Connection, Message, Value};

const INTERFACE: &str = "org.bluez.Agent1";
const MANAGER: &str = "org.bluez.AgentManager1";
const REJECTED: &str = "org.bluez.Error.Rejected";

/// User interaction requested by BlueZ for the outgoing pairing.
///
/// ```text
/// use stilra_bluetooth::PairingPrompt;
/// let request = PairingPrompt::Confirm(123456);
/// assert!(matches!(request, PairingPrompt::Confirm(_)));
/// ```
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum PairingPrompt {
    Confirm(u32),
    Pin,
    Passkey,
    DisplayPasskey(u32),
}

#[derive(Default)]
pub(crate) struct Agent {
    registered: bool,
    pairing: Option<String>,
    request: Option<(Message, PairingPrompt)>,
    display: Option<(u32, PairingPrompt)>,
    pub(super) discovery: Option<String>,
    /// What was asked for while a start or stop was still unanswered.
    pub(super) wanted: Option<bool>,
}

impl Agent {
    pub(super) fn sync_discovery(&mut self, objects: &stilra_dbus::object_manager::Objects) {
        let Some(path) = self.discovery.as_deref() else {
            return;
        };
        // An invalidated property or failed refresh is not evidence that our session ended.
        let retained = objects
            .get(path, super::ADAPTER)
            .is_some_and(|props| props.flag("Powered") != Some(false));

        if !retained {
            self.discovery = None;
        }
    }

    pub(super) fn discovery_target<'a>(
        &'a self,
        objects: &'a stilra_dbus::object_manager::Objects,
        start: bool,
    ) -> io::Result<Option<&'a str>> {
        if !start {
            return Ok(self
                .discovery
                .as_deref()
                .filter(|path| objects.get(path, super::ADAPTER).is_some()));
        }

        let (adapter, _) = objects
            .all(super::ADAPTER)
            .next()
            .filter(|(_, props)| props.flag("Powered") == Some(true))
            .ok_or_else(unavailable)?;

        // Keep the existing session addressable if another adapter sorts first later.
        Ok(self.discovery.is_none().then_some(adapter))
    }
}

impl Bluetooth {
    pub(super) fn pair_device(&mut self, bus: &mut Connection, path: &str) -> io::Result<()> {
        if self.bluetooth_agent.pairing.is_some() {
            return Ok(());
        }

        if self.bluetooth_agent.registered {
            return self.send_pair(bus, path.to_owned());
        }

        let call = self.bluez_call(
            "/org/bluez",
            MANAGER,
            "RegisterAgent",
            vec![
                Value::Path(self.agent_path.clone()),
                Value::String("KeyboardDisplay".into()),
            ],
        )?;
        self.pending.call(bus, call, Pending::RegisterAgent)?;
        self.bluetooth_agent.pairing = Some(path.to_owned());

        Ok(())
    }

    fn send_pair(&mut self, bus: &mut Connection, path: String) -> io::Result<()> {
        let call = self.bluez_call(&path, super::DEVICE, "Pair", vec![])?;
        self.pending.call(bus, call, Pending::Pair)?;
        self.bluetooth_agent.pairing = Some(path);

        Ok(())
    }

    pub(super) fn bluetooth_reply(
        &mut self,
        bus: &mut Connection,
        pending: Pending,
        success: bool,
    ) -> io::Result<()> {
        match pending {
            Pending::RegisterAgent if success => {
                self.bluetooth_agent.registered = true;

                if let Some(path) = self.bluetooth_agent.pairing.take() {
                    self.send_pair(bus, path)?;
                }
            }
            Pending::Discovery(start, path) if success => {
                self.bluetooth_agent.discovery = start.then_some(path);
                self.sync_discovery();
            }
            Pending::Pair | Pending::RegisterAgent => self.clear_pairing(),
            _ => {}
        }

        // Asked for during the last call. A failed start leaves nothing to stop.
        if let Some(start) = self.bluetooth_agent.wanted.take()
            && start != self.bluetooth_agent.discovery.is_some()
        {
            return self.set_discovery(bus, start);
        }

        Ok(())
    }

    fn clear_pairing(&mut self) {
        self.bluetooth_agent.pairing = None;
        self.bluetooth_agent.request = None;
        self.bluetooth_agent.display = None;
    }

    pub fn pairing_prompt(&self) -> Option<(&str, u32, PairingPrompt)> {
        let agent = &self.bluetooth_agent;
        let path = agent.pairing.as_deref()?;
        let (serial, kind) = agent
            .request
            .as_ref()
            .map(|(call, kind)| (call.serial, *kind))
            .or(agent.display)?;

        Some((path, serial, kind))
    }

    pub fn answer_pairing(
        &mut self,
        bus: &mut Connection,
        serial: u32,
        answer: Option<&str>,
    ) -> io::Result<()> {
        let Some((_, current, kind)) = self.pairing_prompt() else {
            return Ok(());
        };

        if serial != current {
            return Ok(());
        }

        if matches!(kind, PairingPrompt::DisplayPasskey(_)) {
            let path = self
                .bluetooth_agent
                .pairing
                .as_deref()
                .ok_or_else(unavailable)?;
            let call = self.bluez_call(path, super::DEVICE, "CancelPairing", vec![])?;
            self.bluetooth_agent.display = None;

            return self.pending.call(bus, call, Pending::Command);
        }

        let Some((request, _)) = self.bluetooth_agent.request.take() else {
            return Ok(());
        };

        let reply = match (kind, answer) {
            (PairingPrompt::Confirm(_), Some(_)) => request.reply(vec![]),
            (PairingPrompt::Pin, Some(pin))
                if !pin.is_empty() && pin.len() <= 16 && pin.is_ascii() =>
            {
                request.reply(vec![Value::String(pin.into())])
            }

            (PairingPrompt::Passkey, Some(key))
                if !key.is_empty()
                    && key.len() <= 6
                    && key.bytes().all(|byte| byte.is_ascii_digit()) =>
            {
                request.reply(vec![Value::U32(key.parse().expect("at most six digits"))])
            }

            _ => request.error(REJECTED, "Pairing rejected"),
        };

        Self::agent_send(bus, reply)
    }

    /// Handle a call addressed to this pairing agent.
    pub fn dispatch_agent_call(
        &mut self,
        bus: &mut Connection,
        call: &Message,
    ) -> io::Result<bool> {
        if call.kind != stilra_dbus::Kind::Call
            || self.owner().ok() != call.sender.as_deref()
            || call.sender.is_none()
            || call.interface.as_deref() != Some(INTERFACE)
            || call.path.as_deref() != Some(self.agent_path.as_str())
        {
            return Ok(false);
        }

        match call.member.as_deref() {
            Some("Release") => {
                self.bluetooth_agent.registered = false;
                self.clear_pairing();
            }
            Some("Cancel") => {
                self.bluetooth_agent.request = None;
                self.bluetooth_agent.display = None;
            }
            _ => return self.agent_device_call(bus, call),
        }

        Self::agent_send(bus, call.reply(vec![]))?;

        Ok(true)
    }

    fn agent_device_call(&mut self, bus: &mut Connection, call: &Message) -> io::Result<bool> {
        let same_device = matches!(call.body.first(), Some(Value::Path(path))
            if Some(path) == self.bluetooth_agent.pairing.as_ref());

        if !same_device || self.bluetooth_agent.request.is_some() {
            Self::agent_send(bus, call.error(REJECTED, "No matching pairing request"))?;
            return Ok(false);
        }

        let prompt = match (call.member.as_deref(), call.body.as_slice()) {
            (Some("RequestConfirmation"), [_, Value::U32(key)]) => PairingPrompt::Confirm(*key),
            (Some("RequestPinCode"), [_]) => PairingPrompt::Pin,
            (Some("RequestPasskey"), [_]) => PairingPrompt::Passkey,
            (Some("DisplayPasskey"), [_, Value::U32(key), Value::U16(_)]) => {
                self.bluetooth_agent.display =
                    Some((call.serial, PairingPrompt::DisplayPasskey(*key)));
                Self::agent_send(bus, call.reply(vec![]))?;

                return Ok(true);
            }
            _ => {
                Self::agent_send(bus, call.error(REJECTED, "Unsupported pairing request"))?;
                return Ok(false);
            }
        };

        self.bluetooth_agent.display = None;
        self.bluetooth_agent.request = Some((call.clone(), prompt));

        Ok(true)
    }

    fn agent_send(bus: &mut Connection, reply: Message) -> io::Result<()> {
        bus.send(reply)?;

        Ok(())
    }
}

#[cfg(test)]
mod discovery_tests;
