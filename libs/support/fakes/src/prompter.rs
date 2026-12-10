//! gnome-keyring as a client of the Stilra system prompter (Python `keyring_prompt.py`): the
//! test begins prompting, performs a password prompt and reads the prompter's `PromptReady`
//! answers. The gcr `sx-aes-1` exchange text is the caller's: it needs RustCrypto crates that
//! only `stilra-polkit` may depend on, so the keyring-prompt case keeps its Python `Exchange`.

use crate::bus::Peer;
use crate::value::{path, properties, string, text};
use std::io::Result;
use stilra_dbus::{Message, Value};

pub const NAME: &str = "org.gnome.keyring.SystemPrompter";
pub const PATH: &str = "/org/gnome/keyring/Prompter";
pub const INTERFACE: &str = "org.gnome.keyring.internal.Prompter";
/// Prompt callback object the journey uses.
pub const CALLBACK: &str = "/org/gnome/keyring/Prompt/p1";

/// The properties gnome-keyring sends for its unlock (or new-keyring) prompt.
pub fn prompt_properties(new: bool) -> Value {
    properties([
        ("title", string("Unlock Keyring")),
        ("message", string("Authentication required")),
        (
            "description",
            string("Enter password for the 'login' keyring to unlock it."),
        ),
        ("password-new", Value::Bool(new)),
        ("continue-label", string("Unlock")),
    ])
}

fn call(peer: &mut Peer, member: &str, body: Vec<Value>) -> Result<u32> {
    peer.send(Message::call(NAME, PATH, INTERFACE, member, body))
}

/// `BeginPrompting` for `callback`; returns the call serial.
pub fn begin_prompting(peer: &mut Peer, callback: &str) -> Result<u32> {
    call(peer, "BeginPrompting", vec![path(callback)])
}

/// `StopPrompting` for `callback`; returns the call serial.
pub fn stop_prompting(peer: &mut Peer, callback: &str) -> Result<u32> {
    call(peer, "StopPrompting", vec![path(callback)])
}

/// `PerformPrompt` carrying an arbitrary exchange text; returns the call serial.
pub fn perform(peer: &mut Peer, callback: &str, new: bool, exchange: &str) -> Result<u32> {
    let body = vec![
        path(callback),
        string("password"),
        prompt_properties(new),
        string(exchange),
    ];
    call(peer, "PerformPrompt", body)
}

/// What the prompter reported in `PromptReady`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    /// `""` on the first call, then `yes` or `no`.
    pub reply: String,
    pub exchange: String,
}

/// Wait for the prompter's next `PromptReady` call and acknowledge it.
pub fn ready(peer: &mut Peer) -> Result<Ready> {
    let request = peer.call_from("PromptReady")?;
    peer.send(request.reply(vec![]))?;

    Ok(Ready {
        reply: text(&request.body[0]).into(),
        exchange: text(&request.body[2]).into(),
    })
}

/// Block until `name` has an owner, with no polling: subscribe first, then ask.
pub fn wait_owned(peer: &mut Peer, name: &str) -> Result<()> {
    let rule = stilra_dbus::owner_changed_rule(name);
    let serial = peer.bus.add_match(&rule)?;
    peer.reply_to(serial)?;
    let ask = Message::bus("NameHasOwner", vec![string(name)]);
    let serial = peer.send(ask)?;

    if peer.reply_to(serial)?.body == [Value::Bool(true)] {
        return Ok(());
    }

    peer.receive(|message| {
        message.member.as_deref() == Some("NameOwnerChanged")
            && message
                .body
                .first()
                .is_some_and(|first| text(first) == name)
            && message
                .body
                .get(2)
                .is_some_and(|owner| !text(owner).is_empty())
    })
    .map(drop)
}

/// The unique name that owns `name`.
pub fn owner_of(peer: &mut Peer, name: &str) -> Result<String> {
    let serial = peer.send(Message::bus("GetNameOwner", vec![string(name)]))?;
    Ok(text(&peer.reply_to(serial)?.body[0]).into())
}

/// Send `target` a `NameOwnerChanged` that claims this peer owns nothing it should: the
/// prompter must ignore a signal that does not come from the bus.
pub fn forge_owner_changed(peer: &mut Peer, target: &str) -> Result<()> {
    let me = string(&peer.unique);
    let mut forged = Message::signal(
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameOwnerChanged",
        vec![me.clone(), me, string("")],
    );
    forged.destination = Some(target.into());

    peer.send(forged).map(drop)
}
