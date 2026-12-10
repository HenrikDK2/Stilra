//! The portal file chooser caller against a scripted portal frontend that checks the call.

use stilra_dbus::testing::TestBus;
use stilra_dbus::{Message, Value};
use stilra_fakes::bus::Peer;
use stilra_fakes::filechooser::{self, Response};
use stilra_fakes::value::{path, properties, string, strings, text, variant};

const HANDLE: &str = "/org/freedesktop/portal/desktop/request/journey/one";

fn frontend(address: &str, answer: Vec<Value>) -> std::thread::JoinHandle<Message> {
    let mut portal = Peer::connect(address).expect("portal");
    portal.claim(filechooser::NAME).expect("claim");

    std::thread::spawn(move || {
        let call = portal
            .receive(|message| {
                message.member.is_some()
                    && message.interface.as_deref() == Some(filechooser::INTERFACE)
            })
            .expect("call");
        portal.send(call.reply(vec![path(HANDLE)])).expect("reply");
        let mut signal = Message::signal(HANDLE, filechooser::REQUEST, "Response", answer);
        signal.destination = call.sender.clone();
        portal.send(signal).expect("signal");

        call
    })
}

#[test]
fn open_file_passes_parent_title_and_options_and_returns_the_uris() {
    let Some(bus) = TestBus::start() else { return };
    let answer = vec![
        Value::U32(0),
        properties([("uris", strings(["file:///home/journey/a.txt"]))]),
    ];
    let portal = frontend(bus.address(), answer);
    let mut client = Peer::connect(bus.address()).expect("client");
    let options = properties([("multiple", variant(Value::Bool(true)))]);
    let response = filechooser::choose(
        &mut client,
        "OpenFile",
        "wayland:abc",
        "Open",
        options.clone(),
    )
    .expect("choose");

    assert_eq!(
        response,
        Response {
            code: 0,
            uris: vec!["file:///home/journey/a.txt".into()]
        }
    );
    drop(client);
    let call = portal.join().expect("portal thread");
    assert_eq!(call.member.as_deref(), Some("OpenFile"));
    assert_eq!(call.path.as_deref(), Some(filechooser::PATH));
    assert_eq!(text(&call.body[0]), "wayland:abc");
    assert_eq!(text(&call.body[1]), "Open");
    assert_eq!(call.body[2], options);
    let _ = string("");
}

#[test]
fn a_cancelled_save_has_code_one_and_no_uris() {
    let Some(bus) = TestBus::start() else { return };
    let portal = frontend(bus.address(), vec![Value::U32(1), properties([])]);
    let mut client = Peer::connect(bus.address()).expect("client");
    let response =
        filechooser::choose(&mut client, "SaveFile", "", "Save", properties([])).expect("choose");

    assert_eq!(
        response,
        Response {
            code: 1,
            uris: vec![]
        }
    );
    drop(client);
    assert_eq!(
        portal.join().expect("portal thread").member.as_deref(),
        Some("SaveFile")
    );
}
