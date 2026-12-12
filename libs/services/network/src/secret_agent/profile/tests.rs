use super::*;
use std::os::{
    linux::net::SocketAddrExt,
    unix::net::{SocketAddr, UnixListener},
};
use stilra_dbus::{Connection, Message};

// Also run with an allocation watcher that rejects the synthetic canary at
// free/realloc boundaries, including after an error and an unsent reply.
#[test]
fn pending_secret_copies() {
    let mut secrets = Secrets::new();
    secrets.insert("password".into(), "synthetic-erasure-canary".into());
    let mut queued = secrets.clone();
    queued.clear();
    assert_eq!(&*secrets["password"], "synthetic-erasure-canary");

    let name = format!("stilra-test-erasure-{}", std::process::id());
    let address = SocketAddr::from_abstract_name(&name).unwrap();
    let _listener = UnixListener::bind_addr(&address).unwrap();
    let mut bus = Connection::connect(&format!("unix:abstract={name}")).unwrap();
    bus.protect_credentials();
    let mut call = Message::bus("GetSecrets", vec![]);
    call.serial = 9;
    let mut bad = reply(VPN.into(), secrets.clone());
    bad.push(Value::String("invalid\0text".into()));
    assert!(bus.send(call.reply(bad)).is_err());

    let body = reply(VPN.into(), secrets);
    assert_eq!(body[0].ty().signature(), "a{sa{sv}}");
    assert!(bus.send(call.reply(body)).is_ok());
    // Drop while the server is still waiting for authentication.
    drop(bus);
}
