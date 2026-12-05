//! BlueZ fixture: one adapter, paired and discoverable devices, a pairing agent client.
use crate::wire::*;
use crate::{Service, log};
use stilra_dbus::{Connection, Kind, Message, Value, testing::FixtureObjects};

const ADAPTER_PATH: &str = "/org/bluez/hci0";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const AGENT: &str = "org.bluez.Agent1";
/// Passkey shown for numeric-comparison pairing.
const PASSKEY: u32 = 123_456;
/// Error a rejected pairing returns.
const REJECTED: &str = "org.bluez.Error.AuthenticationRejected";

#[derive(Clone, Copy, PartialEq)]
enum Pairing {
    Confirm,
    Pin,
}

#[derive(Clone, Copy, PartialEq)]
enum Link {
    Unpaired,
    Paired,
    Connected,
}

struct Device {
    path: String,
    alias: &'static str,
    icon: &'static str,
    link: Link,
    trusted: bool,
    /// Devices not shown yet appear when discovery starts.
    shown: bool,
    pairing: Pairing,
}

struct Request {
    call: Message,
    device: usize,
    agent_serial: u32,
}

pub struct Bluez {
    objects: FixtureObjects,
    devices: Vec<Device>,
    agent: Option<(String, String)>,
    request: Option<Request>,
}

fn device(id: &str, alias: &'static str, icon: &'static str, link: Link) -> Device {
    Device {
        path: format!("{ADAPTER_PATH}/dev_{id}"),
        alias,
        icon,
        link,
        trusted: false,
        shown: true,
        pairing: Pairing::Confirm,
    }
}

impl Bluez {
    pub fn new() -> Self {
        let mut speaker = device("speaker", "Speaker", "audio-speakers", Link::Unpaired);
        speaker.shown = false;
        let mut numpad = device("numpad", "Numpad", "input-keyboard", Link::Unpaired);
        numpad.shown = false;
        numpad.pairing = Pairing::Pin;

        let devices = vec![
            device("headset", "Headset", "audio-headset", Link::Connected),
            device("keyboard", "Keyboard", "input-keyboard", Link::Paired),
            speaker,
            numpad,
        ];
        let mut objects = FixtureObjects::new("/");
        objects.insert(
            ADAPTER_PATH,
            ADAPTER,
            [
                ("Powered", Value::Bool(true)),
                ("Discovering", Value::Bool(false)),
            ],
        );

        for device in devices.iter().filter(|device| device.shown) {
            objects.insert(&device.path, DEVICE, Self::device_properties(device));
        }

        Self {
            objects,
            devices,
            agent: None,
            request: None,
        }
    }

    fn device_properties(device: &Device) -> [(&'static str, Value); 7] {
        let [paired, connected, trusted] = Self::link_properties(device);

        [
            ("Alias", string(device.alias)),
            ("Name", string(device.alias)),
            ("Icon", string(device.icon)),
            ("Adapter", path(ADAPTER_PATH)),
            paired,
            connected,
            trusted,
        ]
    }

    fn link_properties(device: &Device) -> [(&'static str, Value); 3] {
        [
            ("Paired", Value::Bool(device.link != Link::Unpaired)),
            ("Connected", Value::Bool(device.link == Link::Connected)),
            ("Trusted", Value::Bool(device.trusted)),
        ]
    }

    fn set_discovery(&mut self, bus: &mut Connection, on: bool) {
        log(
            "bluez",
            format_args!("discovery {}", if on { "on" } else { "off" }),
        );
        bus.send(
            self.objects
                .set(ADAPTER_PATH, ADAPTER, "Discovering", Value::Bool(on))
                .unwrap(),
        )
        .unwrap();

        for device in self.devices.iter_mut().filter(|d| on && !d.shown) {
            device.shown = true;
            bus.send(
                self.objects
                    .add(&device.path, DEVICE, Self::device_properties(device)),
            )
            .unwrap();
        }
    }

    fn update(&mut self, bus: &mut Connection, index: usize) {
        let device = &self.devices[index];

        if device.shown {
            bus.send(
                self.objects
                    .update(&device.path, DEVICE, Self::link_properties(device))
                    .unwrap(),
            )
            .unwrap();
        }
    }

    fn pair(&mut self, bus: &mut Connection, call: &Message, index: usize) {
        let alias = self.devices[index].alias;
        log("bluez", format_args!("pair {alias}"));

        let Some((owner, agent_path)) = self.agent.clone() else {
            bus.send(call.error("org.bluez.Error.AuthenticationFailed", "no agent"))
                .unwrap();
            return;
        };

        let device_path = path(&self.devices[index].path);

        let (member, body) = match self.devices[index].pairing {
            Pairing::Confirm => (
                "RequestConfirmation",
                vec![device_path, Value::U32(PASSKEY)],
            ),
            Pairing::Pin => ("RequestPinCode", vec![device_path]),
        };

        let ask = Message::call(&owner, &agent_path, AGENT, member, body);
        let agent_serial = bus.send(ask).unwrap();

        self.request = Some(Request {
            call: call.clone(),
            device: index,
            agent_serial,
        });
    }

    /// The agent answered a pairing question: finish or fail the pending `Pair` call.
    fn agent_answer(&mut self, bus: &mut Connection, answer: &Message) {
        let Some(request) = self.request.take() else {
            return;
        };

        if answer.kind == Kind::Error {
            log("bluez", "rejected");
            bus.send(request.call.error(REJECTED, "rejected")).unwrap();
            return;
        }

        match answer.body.first() {
            Some(Value::String(pin)) => log("bluez", format_args!("pin {pin}")),
            _ => log("bluez", "confirmed"),
        }

        self.devices[request.device].link = Link::Paired;
        self.update(bus, request.device);
        bus.send(request.call.reply(vec![])).unwrap();
    }

    fn call(&mut self, bus: &mut Connection, msg: &Message) -> Result<Vec<Value>, String> {
        if let Some(body) = self.objects.body(msg) {
            return Ok(body);
        }

        let member = msg.member.as_deref().unwrap_or("");
        let target = self
            .devices
            .iter()
            .position(|d| Some(d.path.as_str()) == msg.path.as_deref());

        match (member, target) {
            ("Set", Some(index)) => {
                let [_, Value::String(property), Value::Variant(value)] = msg.body.as_slice()
                else {
                    return Err("bad device property".into());
                };

                let Value::Bool(trusted) = **value else {
                    return Err("bad Trusted value".into());
                };

                if property != "Trusted" {
                    return Err("unexpected device property".into());
                }

                let device = &mut self.devices[index];
                device.trusted = trusted;
                log("bluez", format_args!("trusted {} {trusted}", device.alias));
                self.update(bus, index);

                Ok(vec![])
            }
            ("Set", None) => {
                let requested = msg.body.get(2);
                let powered =
                    matches!(requested, Some(Value::Variant(v)) if **v == Value::Bool(true));
                log(
                    "bluez",
                    format_args!("power {}", if powered { "on" } else { "off" }),
                );
                bus.send(
                    self.objects
                        .set(ADAPTER_PATH, ADAPTER, "Powered", Value::Bool(powered))
                        .unwrap(),
                )
                .unwrap();
                Ok(vec![])
            }
            ("StartDiscovery", _) => {
                self.set_discovery(bus, true);
                Ok(vec![])
            }
            ("StopDiscovery", _) => {
                self.set_discovery(bus, false);
                Ok(vec![])
            }
            ("RegisterAgent", _) => {
                let [Value::Path(agent), Value::String(capability)] = msg.body.as_slice() else {
                    return Err("bad RegisterAgent".into());
                };

                log("bluez", format_args!("agent {capability}"));
                self.agent = Some((msg.sender.clone().unwrap_or_default(), agent.clone()));
                Ok(vec![])
            }
            ("RequestDefaultAgent" | "UnregisterAgent", _) => Ok(vec![]),
            ("Pair", Some(index)) => {
                self.pair(bus, msg, index);
                Err(String::new())
            }
            ("Connect" | "Disconnect", Some(index)) => {
                let connect = member == "Connect";
                let device = &mut self.devices[index];
                log(
                    "bluez",
                    format_args!("{} {}", member.to_lowercase(), device.alias),
                );
                device.link = if connect {
                    Link::Connected
                } else {
                    Link::Paired
                };
                self.update(bus, index);
                Ok(vec![])
            }
            _ => Err(format!("unexpected {member}")),
        }
    }
}

impl Service for Bluez {
    fn label(&self) -> &'static str {
        "bluez"
    }

    fn bus_name(&self) -> Option<&'static str> {
        Some("org.bluez")
    }

    fn system(&self) -> bool {
        true
    }

    fn handle(&mut self, bus: &mut Connection, msg: &Message) {
        let pending = self.request.as_ref().map(|r| r.agent_serial);

        if msg.kind != Kind::Call {
            if pending.is_some() && msg.reply_serial == pending {
                self.agent_answer(bus, msg);
            }

            return;
        }

        match self.call(bus, msg) {
            Ok(body) => bus.send(msg.reply(body)).unwrap(),
            // A deferred reply: `Pair` answers once the agent has.
            Err(text) if text.is_empty() => 0,
            Err(text) => {
                log("bluez", &text);
                bus.send(msg.error("org.freedesktop.DBus.Error.NotSupported", &text))
                    .unwrap()
            }
        };
    }
}
