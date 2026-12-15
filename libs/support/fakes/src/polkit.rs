//! A private polkit authority and logind session lookup (Python `polkit_cases.py`).
//!
//! The test drives the conversation: it serves the agent's registration, sends
//! `BeginAuthentication` and waits for the agent's answer, all on its own thread.

use crate::bus::Peer;
use crate::value::{path, properties, string, string_map};
use std::io::Result;
use std::os::unix::fs::MetadataExt;
use stilra_dbus::{Message, Type, Value};

pub const AUTHORITY: &str = "org.freedesktop.PolicyKit1";
pub const LOGIN: &str = "org.freedesktop.login1";
pub const AGENT: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
/// Object path the Stilra agent registers.
pub const AGENT_PATH: &str = "/org/stilra/PolicyKit1/AuthenticationAgent";
pub const SESSION_PATH: &str = "/session";

/// The unprivileged PAM helper script `STILRA_POLKIT_HELPER` points at: it reads the cookie,
/// asks for a password and accepts only cookie `authorize` with password `secret`.
pub const HELPER_SCRIPT: &str = "#!/bin/sh\n\
read -r cookie\n\
printf 'PAM_PROMPT_ECHO_OFF Password:\\n'\n\
read -r password\n\
if [ \"$cookie\" = authorize ] && [ \"$password\" = secret ]; then\n\
  printf 'SUCCESS\\n'\n\
else\n  printf 'FAILURE\\n'\nfi\n";

pub struct Authority {
    pub peer: Peer,
}

/// The agent that registered, addressed by its unique bus name.
#[derive(Clone, Debug)]
pub struct Agent {
    pub sender: String,
}

impl Authority {
    /// Connect to the bus at `address` and own `org.freedesktop.login1` and the authority name.
    pub fn start(address: &str) -> Result<Self> {
        let mut peer = Peer::connect(address)?;

        for name in [LOGIN, AUTHORITY] {
            peer.claim(name)?;
        }

        Ok(Self { peer })
    }

    /// Drop the authority name and own it again, as after a polkitd restart.
    pub fn reown(&mut self) -> Result<()> {
        self.peer.release(AUTHORITY)?;
        self.peer.claim(AUTHORITY)
    }

    /// Serve the agent's startup: the logind session lookup for its pid, the session `Id`
    /// property (`session_id`) and `RegisterAuthenticationAgent` for that session.
    pub fn serve_registration(&mut self, session_id: &str) -> Result<Agent> {
        let lookup = self.peer.call_from("GetSessionByPID")?;
        self.peer.send(lookup.reply(vec![path(SESSION_PATH)]))?;

        let identity = self.peer.call_from("Get")?;
        assert_eq!(
            identity.body,
            [string(&format!("{LOGIN}.Session")), string("Id")]
        );
        let id = Value::Variant(Box::new(string(session_id)));
        self.peer.send(identity.reply(vec![id]))?;

        let register = self.peer.call_from("RegisterAuthenticationAgent")?;
        let subject = Value::Struct(vec![
            string("unix-session"),
            properties([("session-id", string(session_id))]),
        ]);
        assert_eq!(register.body.first(), Some(&subject));
        // polkit declares the agent object path as a string: (sa{sv})ss.
        assert_eq!(register.body.last(), Some(&string(AGENT_PATH)));
        self.peer.send(register.reply(vec![]))?;

        Ok(Agent {
            sender: register.sender.clone().expect("bus sets the sender"),
        })
    }

    /// Ask the agent to authenticate the current user for a journey action; returns the call
    /// serial to pass to [`Authority::response`].
    pub fn begin_authentication(&mut self, agent: &Agent, cookie: &str) -> Result<u32> {
        let uid = std::fs::metadata("/proc/self")?.uid();
        let identity = Value::Struct(vec![
            string("unix-user"),
            properties([("uid", Value::U32(uid))]),
        ]);
        let identities = Value::Array(Type::parse("(sa{sv})")?.remove(0), vec![identity]);
        let body = vec![
            string("org.stilra.journey.authorize"),
            string("Authorize the journey action"),
            string(""),
            string_map([("command_line", "/run/current-system/sw/bin/true")]),
            string(cookie),
            identities,
        ];

        self.peer.send(Message::call(
            &agent.sender,
            AGENT_PATH,
            AGENT,
            "BeginAuthentication",
            body,
        ))
    }

    /// The agent's answer to a call made earlier: a method return, or the error that
    /// `error_name` carries (`org.freedesktop.PolicyKit1.Error.Cancelled`).
    pub fn response(&mut self, serial: u32) -> Result<Message> {
        self.peer.reply_to(serial)
    }

    /// Serve the agent's `UnregisterAuthenticationAgent` on shutdown.
    pub fn serve_unregister(&mut self) -> Result<()> {
        let call = self.peer.call_from("UnregisterAuthenticationAgent")?;
        self.peer.send(call.reply(vec![])).map(drop)
    }
}
