//! A portal file chooser caller, the part of Firefox's Ctrl+S and Ctrl+O the Stilra side
//! sees: `org.freedesktop.portal.FileChooser.OpenFile` or `SaveFile` on the portal frontend,
//! then the `Response` signal of the returned request. The browser itself is not needed to
//! prove that Stilra's chooser backend lists, selects and answers.

use crate::bus::Peer;
use crate::value::{lookup, string};
use std::io::{Error, ErrorKind, Result};
use stilra_dbus::{Kind, Message, Value};

pub const NAME: &str = "org.freedesktop.portal.Desktop";
pub const PATH: &str = "/org/freedesktop/portal/desktop";
pub const INTERFACE: &str = "org.freedesktop.portal.FileChooser";
pub const REQUEST: &str = "org.freedesktop.portal.Request";

/// The answer in a request's `Response` signal. `code` is 0 on success, 1 when cancelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub code: u32,
    pub uris: Vec<String>,
}

/// `OpenFile` or `SaveFile` (`method`) with the caller's window handle, title and `a{sv}`
/// options; blocks until the request answers.
pub fn choose(
    peer: &mut Peer,
    method: &str,
    parent: &str,
    title: &str,
    options: Value,
) -> Result<Response> {
    let rule = format!("type='signal',interface='{REQUEST}',member='Response'");
    let added = peer.bus.add_match(&rule)?;
    peer.reply_to(added)?;
    let call = Message::call(
        NAME,
        PATH,
        INTERFACE,
        method,
        vec![string(parent), string(title), options],
    );
    let serial = peer.send(call)?;
    let answer = peer.reply_to(serial)?;
    let Some(Value::Path(handle)) = answer.body.first() else {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("no request handle: {answer:?}"),
        ));
    };

    let handle = handle.clone();
    let signal = peer.receive(|message| {
        message.kind == Kind::Signal
            && message.member.as_deref() == Some("Response")
            && message.path.as_deref() == Some(handle.as_str())
    })?;

    parse(&signal.body)
}

fn parse(body: &[Value]) -> Result<Response> {
    let [Value::U32(code), results] = body else {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("bad Response {body:?}"),
        ));
    };

    let uris = match lookup(results, "uris") {
        Some(Value::Array(_, items)) => items
            .iter()
            .map(|item| crate::value::text(item).to_owned())
            .collect(),
        _ => Vec::new(),
    };

    Ok(Response { code: *code, uris })
}
