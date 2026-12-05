use crate::{Change, Pending, System, unavailable};
use std::io;
use stilra_dbus::{Message, Value};

const PATH: &str = "/org/stilra/Panel/Agent";
const INTERFACE: &str = "org.bluez.Agent1";
const MANAGER: &str = "org.bluez.AgentManager1";
const REJECTED: &str = "org.bluez.Error.Rejected";

/// User interaction requested by BlueZ for the outgoing pairing.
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
}

impl System {
    pub(super) fn pair_device(&mut self, path: &str) -> io::Result<()> {
        if self.bluetooth_agent.pairing.is_some() {
            return Ok(());
        }

        if self.bluetooth_agent.registered {
            return self.send_pair(path.to_owned());
        }

        let call = self.bluez_call(
            "/org/bluez",
            MANAGER,
            "RegisterAgent",
            vec![
                Value::Path(PATH.into()),
                Value::String("KeyboardDisplay".into()),
            ],
        )?;
        self.send(Change::Bluetooth, call, Pending::RegisterAgent)?;
        self.bluetooth_agent.pairing = Some(path.to_owned());

        Ok(())
    }

    fn send_pair(&mut self, path: String) -> io::Result<()> {
        let call = self.bluez_call(&path, super::DEVICE, "Pair", vec![])?;
        self.send(Change::Bluetooth, call, Pending::Pair)?;
        self.bluetooth_agent.pairing = Some(path);

        Ok(())
    }

    pub(crate) fn bluetooth_reply(&mut self, pending: Pending, success: bool) -> io::Result<()> {
        match pending {
            Pending::RegisterAgent if success => {
                self.bluetooth_agent.registered = true;

                if let Some(path) = self.bluetooth_agent.pairing.take() {
                    self.send_pair(path)?;
                }
            }
            Pending::Discovery(start, path) if success => {
                self.bluetooth_agent.discovery = start.then_some(path);
                self.sync_discovery();
            }
            Pending::Pair | Pending::RegisterAgent => self.clear_pairing(),
            _ => {}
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

    pub fn answer_pairing(&mut self, serial: u32, answer: Option<&str>) -> io::Result<()> {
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

            return self.send(Change::Bluetooth, call, Pending::Command);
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
                request.reply(vec![Value::U32(key.parse().unwrap())])
            }

            _ => request.error(REJECTED, "Pairing rejected"),
        };

        self.agent_send(reply)
    }

    pub(crate) fn agent_call(&mut self, call: Message) -> io::Result<Option<Change>> {
        if self.owner(Change::Bluetooth).ok() != call.sender.as_deref()
            || call.sender.is_none()
            || call.interface.as_deref() != Some(INTERFACE)
            || call.path.as_deref() != Some(PATH)
        {
            return Ok(None);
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
            _ => return self.agent_device_call(call),
        }

        self.agent_send(call.reply(vec![]))?;

        Ok(Some(Change::Bluetooth))
    }

    fn agent_device_call(&mut self, call: Message) -> io::Result<Option<Change>> {
        let same_device = matches!(call.body.first(), Some(Value::Path(path))
            if Some(path) == self.bluetooth_agent.pairing.as_ref());

        if !same_device || self.bluetooth_agent.request.is_some() {
            self.agent_send(call.error(REJECTED, "No matching pairing request"))?;
            return Ok(None);
        }

        let prompt = match (call.member.as_deref(), call.body.as_slice()) {
            (Some("RequestConfirmation"), [_, Value::U32(key)]) => PairingPrompt::Confirm(*key),
            (Some("RequestPinCode"), [_]) => PairingPrompt::Pin,
            (Some("RequestPasskey"), [_]) => PairingPrompt::Passkey,
            (Some("DisplayPasskey"), [_, Value::U32(key), Value::U16(_)]) => {
                self.bluetooth_agent.display =
                    Some((call.serial, PairingPrompt::DisplayPasskey(*key)));
                self.agent_send(call.reply(vec![]))?;

                return Ok(Some(Change::Bluetooth));
            }
            _ => {
                self.agent_send(call.error(REJECTED, "Unsupported pairing request"))?;
                return Ok(None);
            }
        };

        self.bluetooth_agent.display = None;
        self.bluetooth_agent.request = Some((call, prompt));

        Ok(Some(Change::Bluetooth))
    }

    fn agent_send(&mut self, reply: Message) -> io::Result<()> {
        self.bus.as_mut().ok_or_else(unavailable)?.send(reply)?;

        Ok(())
    }
}
