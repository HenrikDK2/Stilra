//! Exercise the real system → session bus bridge with a private manager and daemon.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{MEDIA, Services};
use panel_media::Media;
use panel_system::System;
use std::os::fd::AsFd;
use stilra_dbus::{
    Value,
    testing::{FixtureObjects, TestBus},
};
use stilra_notifications::{Claim, Server};
use stilra_sys::event::{Poll, Timer};

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const MANAGER: u64 = 1 << 32;
const NOTIFICATIONS: u64 = MANAGER + 1;
const TIMEOUT: u64 = MANAGER + 2;

#[test]
fn wireguard_activation_reaches_history_once_under_dnd_without_profile_details() {
    let bus = TestBus::start().expect("service test requires a private D-Bus daemon");
    let mut nm = bus.peer();
    let serial = nm.bus.request_name(NM, 0).unwrap();
    nm.reply(serial);
    let mut objects = FixtureObjects::new("/org/freedesktop");
    objects.insert(
        ROOT,
        NM,
        [
            ("State", Value::U32(70)),
            ("WirelessEnabled", Value::Bool(true)),
        ],
    );
    objects.insert(
        "/initial",
        ACTIVE,
        [
            ("Type", Value::String("vpn".into())),
            ("State", Value::U32(2)),
        ],
    );

    let mut daemon = bus.peer();
    let mut server = Server::attach(&mut daemon.bus).unwrap();
    while server.claim_event() != Some(Claim::Serving) {
        let message = daemon.receive(|_| true);
        server.dispatch(&mut daemon.bus, &message).unwrap();
    }
    server.set_dnd(true);
    let mut services = Services {
        pending_brightness: Default::default(),
        system: System::with_bus(Some(bus.peer().bus), &bus.sandbox().join("no-backlight"))
            .unwrap(),
        media: Media::connect(Some(bus.address()), None),
        tray: None,
        color: Default::default(),
        mic_cue: false,
        system_changes: Vec::new(),
    };
    let poll = Poll::new().unwrap();
    poll.watch(nm.bus.as_fd(), MANAGER).unwrap();
    poll.watch(daemon.bus.as_fd(), NOTIFICATIONS).unwrap();
    let guard = Timer::registered(&poll, TIMEOUT).unwrap();
    guard.set(3_000_000_000).unwrap();
    let mut started = false;

    loop {
        if !started
            && services.system.network().is_some()
            && services.media.notifications().available()
        {
            started = true;
            activate(&mut nm.bus, &mut objects);
        }
        watch(&poll, &services);
        match poll.wait().unwrap() {
            TIMEOUT => panic!("private bus did not complete"),
            MANAGER => {
                for call in nm.bus.poll_read().unwrap() {
                    if let Some(reply) = objects.reply(&call) {
                        nm.bus.send(reply).unwrap();
                    }
                }
            }
            NOTIFICATIONS => {
                for call in daemon.bus.poll_read().unwrap() {
                    server.dispatch(&mut daemon.bus, &call).unwrap();
                    if call.member.as_deref() == Some("SetDnd") {
                        let history = server.history();
                        assert_eq!(history.history().len(), 1);
                        let note = &history.history()[0];
                        assert_eq!(note.summary, "VPN connected");
                        assert!(!format!("{note:?}").contains("private-office"));
                        assert_eq!(note.urgency, 1);
                        assert_eq!(history.toasts().count(), 0);
                        return;
                    }
                }
            }
            token => {
                services.dispatch(token as u32).unwrap();
                if started
                    && services
                        .system
                        .network()
                        .is_some_and(|network| !network.online())
                {
                    // Same session bus as Notify, so this call is an ordered barrier.
                    services.media.set_dnd(true);
                }
            }
        }
    }
}

fn activate(nm: &mut stilra_dbus::Connection, objects: &mut FixtureObjects) {
    nm.send(objects.add(
        "/wg",
        ACTIVE,
        [
            ("Type", Value::String("wireguard".into())),
            ("Id", Value::String("private-office".into())),
            ("State", Value::U32(1)),
        ],
    ))
    .unwrap();
    for _ in 0..2 {
        nm.send(objects.set("/wg", ACTIVE, "State", Value::U32(2)).unwrap())
            .unwrap();
    }
    // A second signal from NetworkManager describes the same activation.
    nm.send(stilra_dbus::Message::signal(
        "/wg",
        ACTIVE,
        "StateChanged",
        vec![Value::U32(2), Value::U32(0)],
    ))
    .unwrap();
    nm.send(objects.set(ROOT, NM, "State", Value::U32(60)).unwrap())
        .unwrap();
}

fn watch(poll: &Poll, services: &Services) {
    for source in services.system.fds() {
        poll.watch_service(
            source.fd,
            u64::from(source.key << 2),
            true,
            source.writable,
            false,
        )
        .unwrap();
    }
    for source in services.media.fds() {
        poll.watch_service(
            source.fd,
            u64::from((source.key << 2) | MEDIA),
            true,
            source.writable_interest,
            false,
        )
        .unwrap();
    }
}

impl Services {
    pub(crate) fn isolated() -> Self {
        Self {
            system: System::with_bus(None, std::path::Path::new("/dev/null")).unwrap(),
            media: Media::connect(None, None),
            tray: None,
            color: Default::default(),
            mic_cue: false,
            system_changes: Vec::new(),
            pending_brightness: Default::default(),
        }
    }
}

#[test]
fn async_service_errors_reach_notification_history_once() {
    let bus = TestBus::start().expect("service test requires a private D-Bus daemon");
    let mut login = bus.peer();
    let serial = login.bus.request_name("org.freedesktop.login1", 0).unwrap();
    login.reply(serial);
    let mut daemon = bus.peer();
    let mut server = Server::attach(&mut daemon.bus).unwrap();
    while server.claim_event() != Some(Claim::Serving) {
        let msg = daemon.receive(|_| true);
        server.dispatch(&mut daemon.bus, &msg).unwrap();
    }

    let mut services = Services::isolated();
    services.system =
        System::with_bus(Some(bus.peer().bus), &bus.sandbox().join("no-backlight")).unwrap();
    services.media = Media::connect(Some(bus.address()), None);
    let poll = Poll::new().unwrap();
    poll.watch(login.bus.as_fd(), MANAGER).unwrap();
    poll.watch(daemon.bus.as_fd(), NOTIFICATIONS).unwrap();
    let guard = Timer::registered(&poll, TIMEOUT).unwrap();
    guard.set(3_000_000_000).unwrap();
    let mut denied = false;
    loop {
        watch(&poll, &services);
        match poll.wait().unwrap() {
            TIMEOUT => panic!("missing error notification, denied={denied}"),
            MANAGER => {
                for msg in login.bus.poll_read().unwrap() {
                    if msg.member.as_deref() == Some("GetSessionByPID") {
                        login
                            .bus
                            .send(msg.error("org.example.Denied", "private service detail"))
                            .unwrap();
                        denied = true;
                    }
                }
            }
            NOTIFICATIONS => {
                for msg in daemon.bus.poll_read().unwrap() {
                    server.dispatch(&mut daemon.bus, &msg).unwrap();
                    if msg.member.as_deref() == Some("Notify") {
                        assert!(denied);
                        let notes = server.history().history();
                        assert_eq!(notes.len(), 1);
                        assert_eq!(notes[0].summary, "System control failed");
                        assert!(notes[0].body.is_empty());
                        assert_eq!(notes[0].icon, "dialog-error");
                        assert!(services.system.take_error().is_none());
                        return;
                    }
                }
            }
            token => {
                services.dispatch(token as u32).unwrap();
            }
        }
    }
}
