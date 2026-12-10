//! The Secret Service side of the VPN credential flow (Python `keyring_mock.py`): the Stilra
//! NetworkManager agent searches, reads and stores items, and the test answers each call in
//! order over the peer that owns `org.freedesktop.secrets`.

use crate::bus::Peer;
use crate::value::{bytes, lookup, path, paths, string, string_map, text, variant};
use std::io::Result;
use stilra_dbus::{Message, Value};

pub const NAME: &str = "org.freedesktop.secrets";
pub const SESSION: &str = "/org/freedesktop/secrets/session/test";
pub const ITEM: &str = "/org/freedesktop/secrets/collection/default/item";
const ATTRIBUTES: &str = "org.freedesktop.Secret.Item.Attributes";
const DEFAULT_ALIAS: &str = "/org/freedesktop/secrets/aliases/default";

/// The `(oayays)` secret struct for `text` in the test session.
pub fn secret_value(text: &str) -> Value {
    Value::Struct(vec![
        path(SESSION),
        bytes(b""),
        bytes(text.as_bytes()),
        string("text/plain"),
    ])
}

/// Answer `OpenSession`. When `answering` names the serial of a pending agent call, assert its
/// answer has not arrived before the keyring was consulted.
pub fn open_session(peer: &mut Peer, answering: Option<u32>) -> Result<()> {
    let request = peer.call_from("OpenSession")?;

    if let Some(serial) = answering {
        assert!(
            !peer.has_reply_for(serial),
            "answered before the keyring was consulted"
        );
    }

    assert_eq!(request.body, [string("plain"), variant(string(""))]);

    peer.send(request.reply(vec![variant(string("")), path(SESSION)]))
        .map(drop)
}

/// Serve a `SearchItems` for the VPN secrets of `uuid`: `items` unlocked, `locked` locked.
pub fn search(
    peer: &mut Peer,
    uuid: &str,
    items: &[&str],
    answering: Option<u32>,
    locked: &[&str],
) -> Result<()> {
    open_session(peer, answering)?;
    let request = peer.call_from("SearchItems")?;
    let wanted = string_map([("connection-uuid", uuid), ("setting-name", "vpn")]);
    assert_eq!(request.body, [wanted]);

    peer.send(request.reply(vec![
        paths(items.iter().copied()),
        paths(locked.iter().copied()),
    ]))
    .map(drop)
}

/// Answer a search with one item per `(key, text)` entry, then serve each item's attributes
/// and secret.
pub fn serve_items(
    peer: &mut Peer,
    answering: u32,
    uuid: &str,
    entries: &[(&str, &str)],
) -> Result<()> {
    let item_paths: Vec<String> = (0..entries.len())
        .map(|index| {
            if index == 0 {
                ITEM.into()
            } else {
                format!("{ITEM}{index}")
            }
        })
        .collect();
    search(
        peer,
        uuid,
        &item_paths.iter().map(String::as_str).collect::<Vec<_>>(),
        Some(answering),
        &[],
    )?;

    for (item, (key, secret)) in item_paths.iter().zip(entries) {
        let attributes = peer.call_from("Get")?;
        assert_eq!(attributes.path.as_deref(), Some(item.as_str()));
        peer.send(attributes.reply(vec![variant(string_map([("setting-key", *key)]))]))?;

        let request = peer.call_from("GetSecret")?;
        assert_eq!(request.path.as_deref(), Some(item.as_str()));
        assert_eq!(request.body, [path(SESSION)]);
        peer.send(request.reply(vec![secret_value(secret)]))?;
    }

    Ok(())
}

/// Serve a keyring holding the remembered password `stored-secret`.
pub fn stored_password(peer: &mut Peer, answering: u32) -> Result<()> {
    serve_items(peer, answering, "stored", &[("password", "stored-secret")])
}

/// Serve a keyring holding the remembered password and username.
pub fn stored_identity(peer: &mut Peer, answering: u32, identity: &str) -> Result<()> {
    let entries = [("password", "stored-secret"), ("username", identity)];
    serve_items(peer, answering, "stored", &entries)
}

fn created_attributes(request: &Message) -> &Value {
    let [properties, ..] = request.body.as_slice() else {
        panic!("CreateItem without properties: {:?}", request.body);
    };

    lookup(properties, ATTRIBUTES).expect("item attributes")
}

/// Expect the remembered password, then the profile identity kept beside it, to be stored.
pub fn store(peer: &mut Peer, uuid: &str, secret: &str, identity: Option<&str>) -> Result<()> {
    open_session(peer, None)?;
    let unlock = peer.call_from("Unlock")?;
    assert_eq!(unlock.body, [paths([DEFAULT_ALIAS])]);
    peer.send(unlock.reply(vec![paths([DEFAULT_ALIAS]), path("/")]))?;
    let mut entries = vec![("password", secret)];
    entries.extend(identity.map(|identity| ("username", identity)));

    for (key, secret) in entries {
        let request = peer.call_from("CreateItem")?;
        let attributes = created_attributes(&request);

        for (name, expected) in [
            ("connection-uuid", uuid),
            ("setting-name", "vpn"),
            ("setting-key", key),
        ] {
            assert_eq!(
                text(lookup(attributes, name).expect(name)),
                expected,
                "attribute {name}"
            );
        }

        assert_eq!(request.body[1], secret_value(secret));
        assert_eq!(
            request.body[2],
            Value::Bool(true),
            "items replace by attributes"
        );
        peer.send(request.reply(vec![path(ITEM), path("/")]))?;
    }

    Ok(())
}
