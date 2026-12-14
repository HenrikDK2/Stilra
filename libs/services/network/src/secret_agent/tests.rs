//! Private socket fixture shared by the secret-agent regression modules.

use super::{RESTART_TIMEOUT, SecretAgent, TIMEOUT};
use std::{
    io,
    os::{
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixListener},
    },
    sync::atomic::{AtomicUsize, Ordering},
};
use stilra_dbus::{Connection, NameWatch};
use stilra_sys::event::{Poll, Timer};

pub(super) fn agent(suite: &str) -> (UnixListener, SecretAgent) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let name = format!(
        "stilra-network-{suite}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let address = SocketAddr::from_abstract_name(&name).unwrap();
    let listener = UnixListener::bind_addr(&address).unwrap();
    let mut bus = Connection::connect(&format!("unix:abstract={name}")).unwrap();
    bus.protect_credentials();
    let watch = NameWatch::name(&mut bus, crate::NM).unwrap();
    let poll = Poll::new().unwrap();
    let timer = Timer::registered(&poll, TIMEOUT).unwrap();
    let restart_timer = Timer::registered(&poll, RESTART_TIMEOUT).unwrap();
    let agent = SecretAgent {
        exchange: || Err(io::Error::other("Fixture does not use a keyring")),
        bus,
        watch,
        owner: Some(":1.2".into()),
        registering: None,
        poll,
        timer,
        queue: Default::default(),
        active: None,
        store: None,
        dialog: None,
        prompt_id: 1,
        restarts: Vec::new(),
        vpn_cancels: Vec::new(),
        restart_timer,
    };
    (listener, agent)
}
