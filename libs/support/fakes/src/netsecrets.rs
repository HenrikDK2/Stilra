//! NetworkManager as the Stilra secret agent sees it (Python `network_secrets.py`): the test
//! owns `org.freedesktop.NetworkManager`, accepts the agent's registration, asks it for VPN
//! secrets and serves the profile updates and active-connection list it asks for in return.

use crate::bus::Peer;
use crate::value::{properties, same, sections, string, string_map, strings};
use std::io::Result;
use stilra_dbus::testing::dictionary;
use stilra_dbus::{Message, Value};

pub const NM: &str = "org.freedesktop.NetworkManager";
pub const AGENT: &str = "org.freedesktop.NetworkManager.SecretAgent";
pub const AGENT_PATH: &str = "/org/freedesktop/NetworkManager/SecretAgent";
pub const PROFILE_PATH: &str = "/org/freedesktop/NetworkManager/Settings/1";
const ACTIVE_PATH: &str = "/org/freedesktop/NetworkManager/ActiveConnection/1";

/// A VPN profile as the agent receives it.
#[derive(Clone, Debug)]
pub struct Profile {
    pub uuid: String,
    pub password: Option<String>,
    pub openvpn: bool,
    pub username: Option<String>,
    /// `password-flags` 1 (agent-owned, remembered) rather than 2 (ask each time).
    pub save: bool,
}

impl Profile {
    /// A profile with the journey defaults: `stored-account`, remembered password.
    pub fn new(uuid: &str) -> Self {
        Self {
            uuid: uuid.into(),
            password: None,
            openvpn: false,
            username: Some("stored-account".into()),
            save: true,
        }
    }

    pub fn openvpn(mut self) -> Self {
        self.openvpn = true;
        self
    }

    pub fn username(mut self, username: Option<&str>) -> Self {
        self.username = username.map(Into::into);
        self
    }

    pub fn password(mut self, password: &str) -> Self {
        self.password = Some(password.into());
        self
    }

    pub fn save(mut self, save: bool) -> Self {
        self.save = save;
        self
    }

    /// The `a{sa{sv}}` settings.
    pub fn settings(&self) -> Value {
        let flags = if self.save { "1" } else { "2" };
        let mut data = vec![("password-flags", flags)];
        let mut vpn = vec![];

        if self.openvpn {
            vpn.push(("service-type", string(&format!("{NM}.openvpn"))));
            data.extend([
                ("connection-type", "password"),
                ("challenge-response-flags", "2"),
            ]);
            data.extend(
                self.username
                    .as_deref()
                    .map(|username| ("username", username)),
            );
        }

        vpn.insert(0, ("data", string_map(data)));
        vpn.extend(
            self.password
                .as_deref()
                .map(|password| ("secrets", string_map([("password", password)]))),
        );
        let connection = properties([("uuid", string(&self.uuid)), ("id", string("Journey VPN"))]);

        sections([("connection", connection), ("vpn", properties(vpn))])
    }
}

/// The registered agent, by unique name.
#[derive(Clone, Debug)]
pub struct Agent {
    pub sender: String,
}

/// Accept the agent's `RegisterWithCapabilities` (the peer must own [`NM`]).
pub fn register(peer: &mut Peer) -> Result<Agent> {
    let call = peer.call_from("RegisterWithCapabilities")?;
    assert_eq!(
        call.body,
        [string("org.stilra.NetworkAgent"), Value::U32(1)]
    );
    peer.send(call.reply(vec![]))?;

    Ok(Agent {
        sender: call.sender.clone().expect("bus sets the sender"),
    })
}

/// Accept a second registration from the same agent, as after a NetworkManager restart.
pub fn reregister(peer: &mut Peer, agent: &Agent) -> Result<()> {
    let call = peer.call_from("RegisterWithCapabilities")?;
    assert_eq!(call.sender.as_deref(), Some(agent.sender.as_str()));

    peer.send(call.reply(vec![])).map(drop)
}

fn agent_call(peer: &mut Peer, agent: &Agent, member: &str, body: Vec<Value>) -> Result<u32> {
    peer.send(Message::call(
        &agent.sender,
        AGENT_PATH,
        AGENT,
        member,
        body,
    ))
}

/// `GetSecrets` for `profile`; returns the call serial.
pub fn get_secrets(
    peer: &mut Peer,
    agent: &Agent,
    profile: &Profile,
    hints: &[&str],
    flags: u32,
) -> Result<u32> {
    let body = vec![
        profile.settings(),
        Value::Path(PROFILE_PATH.into()),
        string("vpn"),
        strings(hints.iter().copied()),
        Value::U32(flags),
    ];
    agent_call(peer, agent, "GetSecrets", body)
}

/// `SaveSecrets` for `profile`; returns the call serial.
pub fn save_secrets(peer: &mut Peer, agent: &Agent, profile: &Profile) -> Result<u32> {
    agent_call(
        peer,
        agent,
        "SaveSecrets",
        vec![profile.settings(), Value::Path(PROFILE_PATH.into())],
    )
}

/// `CancelGetSecrets` for the journey profile; returns the call serial.
pub fn cancel_get_secrets(peer: &mut Peer, agent: &Agent) -> Result<u32> {
    agent_call(
        peer,
        agent,
        "CancelGetSecrets",
        vec![Value::Path(PROFILE_PATH.into()), string("vpn")],
    )
}

/// Assert the agent answered `serial` with exactly these `vpn` secrets.
pub fn expect_secrets(peer: &mut Peer, serial: u32, secrets: &[(&str, &str)]) -> Result<()> {
    let reply = peer.reply_to(serial)?;
    let expected = sections([(
        "vpn",
        properties([("secrets", string_map(secrets.iter().copied()))]),
    )]);
    assert!(
        same(&reply.body, std::slice::from_ref(&expected)),
        "{:?} != {expected:?}",
        reply.body
    );

    Ok(())
}

/// Assert the agent answered `serial` with the single secret `password`.
pub fn expect_secret(peer: &mut Peer, serial: u32, password: &str) -> Result<()> {
    expect_secrets(peer, serial, &[("password", password)])
}

/// The error name the agent answered `serial` with (for example `...SecretAgent.UserCanceled`).
pub fn expect_error(peer: &mut Peer, serial: u32) -> Result<String> {
    let reply = peer.reply_to(serial)?;
    Ok(reply.error_name.expect("an error reply"))
}

/// Serve `GetManagedObjects` with one active connection to the journey profile, or none.
pub fn activations(peer: &mut Peer, active: bool) -> Result<()> {
    let request = peer.call_from("GetManagedObjects")?;
    let state = properties([
        ("Connection", Value::Path(PROFILE_PATH.into())),
        ("SpecificObject", Value::Path("/".into())),
        ("State", Value::U32(1)),
    ]);
    let objects = active.then(|| {
        let interface = (string(&format!("{NM}.Connection.Active")), state);
        (
            Value::Path(ACTIVE_PATH.into()),
            dictionary("a{sa{sv}}", [interface]),
        )
    });

    peer.send(request.reply(vec![dictionary("a{oa{sa{sv}}}", objects)]))
        .map(drop)
}

/// How a profile update is answered.
#[derive(Clone, Debug)]
pub struct Update {
    pub denied: bool,
    pub persist: bool,
    pub active: bool,
    pub username: String,
}

impl Default for Update {
    fn default() -> Self {
        Self {
            denied: false,
            persist: true,
            active: true,
            username: "typed-user".into(),
        }
    }
}

/// Serve the agent's profile update: it reads the connection's properties and settings, then
/// calls `Update2` with the OpenVPN username (flags 0x41 to persist, else 0x42). Unless
/// denied, the profile takes the new settings and the active-connection list follows.
pub fn username_update(peer: &mut Peer, profile: &mut Profile, update: &Update) -> Result<()> {
    let all = peer.call_from("GetAll")?;
    assert_eq!(all.body, [string(&format!("{NM}.Settings.Connection"))]);
    let state = properties([
        ("Unsaved", Value::Bool(false)),
        ("VersionId", Value::U64(7)),
    ]);
    peer.send(all.reply(vec![state]))?;
    let read = peer.call_from("GetSettings")?;
    peer.send(read.reply(vec![profile.settings()]))?;

    let call = peer.call_from("Update2")?;
    let expected = Profile {
        openvpn: true,
        username: Some(update.username.clone()),
        password: None,
        ..profile.clone()
    };

    let flags = if update.persist { 0x41 } else { 0x42 };
    let version = properties([("version-id", Value::U64(7))]);
    assert!(
        same(
            &call.body,
            &[expected.settings(), Value::U32(flags), version]
        ),
        "unexpected Update2 {:?}",
        call.body
    );

    if update.denied {
        let error = call.error(&format!("{NM}.Settings.PermissionDenied"), "Denied");
        return peer.send(error).map(drop);
    }

    *profile = expected;
    peer.send(call.reply(vec![properties([])]))?;

    activations(peer, update.active)
}
