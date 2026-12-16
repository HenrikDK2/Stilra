//! The portal client against a scripted xdg-desktop-portal frontend on a private
//! dbus-daemon: CreateSession -> SelectSources -> Start -> OpenPipeWireRemote answer through
//! Request.Response signals on the paths the client derives, and the remote arrives as a
//! working descriptor. (wm-portal serves only the impl interfaces; the frontend's
//! OpenPipeWireRemote needs PipeWire, which the portal_cast_stream_pipewire journey runs for real.)

use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    sync::Arc,
    thread,
};

use crate::portal::{Bus, Cast, DESKTOP, DESKTOP_PATH};
use stilra_dbus::{Kind, Message, Type, Value, testing::TestBus};

const SESSION: &str = "/org/freedesktop/portal/desktop/session/1/cast";
const NODE: u32 = 42;
const SERIAL: u64 = 77;

fn handle_token(options: &Value) -> String {
    match options.as_dict_sv().unwrap().get("handle_token") {
        Some(Value::String(token)) => token.clone(),
        other => panic!("handle_token {other:?}"),
    }
}

fn stream_list() -> Value {
    let properties = Value::dict_sv([
        (
            "size".to_owned(),
            Value::Struct(vec![Value::I32(1920), Value::I32(1080)]),
        ),
        ("source_type".to_owned(), Value::U32(1)),
        ("pipewire-serial".to_owned(), Value::U64(SERIAL)),
    ]);
    let element = Type::parse("(ua{sv})").unwrap().remove(0);

    Value::Array(
        element,
        vec![Value::Struct(vec![Value::U32(NODE), properties])],
    )
}

/// Plays the frontend for one cast; returns the socket end paired with the sent remote.
fn frontend(bus: &mut Bus) -> UnixStream {
    let mut kept = None;

    loop {
        let call = bus.receive(|message| message.kind == Kind::Call).unwrap();
        let member = call.member.clone().unwrap_or_default();
        let sender = call.sender.clone().unwrap();
        let request_path = |token: &str| {
            let name = sender.trim_start_matches(':').replace('.', "_");

            format!("{DESKTOP_PATH}/request/{name}/{token}")
        };

        let results = match member.as_str() {
            "CreateSession" => Some((
                handle_token(&call.body[0]),
                vec![("session_handle".to_owned(), Value::String(SESSION.into()))],
            )),
            "SelectSources" => {
                assert_eq!(call.body[0], Value::Path(SESSION.into()));
                let options = call.body[1].as_dict_sv().unwrap();
                assert_eq!(options.get("types"), Some(&&Value::U32(1)));
                Some((handle_token(&call.body[1]), vec![]))
            }
            "Start" => Some((
                handle_token(&call.body[2]),
                vec![("streams".to_owned(), stream_list())],
            )),
            _ => None,
        };

        if let Some((token, results)) = results {
            let path = request_path(&token);
            bus.send(call.reply(vec![Value::Path(path.clone())]))
                .unwrap();
            let body = vec![Value::U32(0), Value::dict_sv(results)];
            let signal = Message::signal(&path, "org.freedesktop.portal.Request", "Response", body);
            bus.send(signal).unwrap();
            continue;
        }

        match member.as_str() {
            "OpenPipeWireRemote" => {
                let (mine, sent) = UnixStream::pair().unwrap();
                let mut reply = call.reply(vec![Value::Fd(0)]);
                reply.fds.push(Arc::new(sent.into()));
                bus.send(reply).unwrap();
                kept = Some(mine);
            }
            "Close" => {
                assert_eq!(call.path.as_deref(), Some(SESSION));
                bus.send(call.reply(vec![])).unwrap();

                return kept.expect("Close after OpenPipeWireRemote");
            }
            other => panic!("unexpected call {other}"),
        }
    }
}

#[test]
fn cast_reaches_a_pipewire_descriptor() {
    let Some(daemon) = TestBus::start() else {
        return;
    };

    let address = daemon.address().to_owned();
    let mut desktop = Bus::connect(&address).unwrap();
    desktop.own(DESKTOP).unwrap();
    let served = thread::spawn(move || frontend(&mut desktop));

    let mut bus = Bus::connect(&address).unwrap();
    bus.wait_owner(DESKTOP).unwrap();
    let cast = Cast::create(&mut bus).unwrap();
    assert_eq!(cast.session, SESSION);
    let streams = cast.start(&mut bus).unwrap();
    assert_eq!(streams.len(), 1);
    assert_eq!(streams[0].node, NODE);
    assert_eq!(streams[0].serial(), SERIAL);
    assert_eq!(streams[0].size(), Some((1920, 1080)));
    assert_eq!(streams[0].source_type(), Some(1));

    let mut remote = UnixStream::from(cast.remote(&mut bus).unwrap());
    cast.close(&mut bus).unwrap();
    let mut kept = served.join().unwrap();
    remote.write_all(b"pw").unwrap();
    drop(remote);
    let mut text = Vec::new();
    kept.read_to_end(&mut text).unwrap();
    assert_eq!(text, b"pw", "the remote is the frontend's socket");
}

#[test]
fn owning_a_taken_name_fails() {
    let Some(daemon) = TestBus::start() else {
        return;
    };

    let mut first = Bus::connect(daemon.address()).unwrap();
    let mut second = Bus::connect(daemon.address()).unwrap();
    first.own("org.stilra.BenchFixture").unwrap();
    assert!(second.own("org.stilra.BenchFixture").is_err());
}
