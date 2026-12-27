use super::*;
use std::{collections::BTreeMap, process};

fn own_uid() -> u32 {
    std::fs::metadata("/proc/self").unwrap().uid()
}

fn png() -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("peers-{}.png", process::id()));
    let image = stilra_image_api::Image {
        width: 2,
        height: 2,
        pixels: vec![0xff00_00ff; 4],
    };
    std::fs::write(&path, stilra_image_encode::Png::encode(&image).unwrap()).unwrap();
    path
}

fn hints(path: &str) -> BTreeMap<&'static str, Value> {
    BTreeMap::from([("image-path", Value::String(path.into()))])
}

#[test]
fn a_peer_of_this_process_may_name_files() {
    let mut peers = Peers::default();
    let (pid, uid) = (process::id(), own_uid());
    peers.resolve_with(move |_| Some(Peer { pid, uid }));
    assert!(peers.may_name_files(":1.5"));
}

#[test]
fn another_user_a_confined_process_or_an_unknown_peer_may_not() {
    let mut peers = Peers::default();
    let (pid, uid) = (process::id(), own_uid());
    peers.resolve_with(move |sender| match sender {
        ":1.1" => Some(Peer { pid, uid: uid + 1 }),
        // Not in this mount namespace or root: a process that has exited reads the same way.
        ":1.2" => Some(Peer { pid: u32::MAX, uid }),
        _ => None,
    });

    for sender in [":1.1", ":1.2", ":1.3"] {
        assert!(!peers.may_name_files(sender), "{sender}");
    }
}

#[test]
fn image_paths_are_read_only_for_peers_that_may_name_files() {
    let path = png();
    let text = path.to_str().unwrap();
    let hint = hints(text);
    let refs: BTreeMap<&str, &Value> = hint.iter().map(|(k, v)| (*k, v)).collect();

    assert!(crate::Image::from_hints(&refs, "", true).is_some());
    assert!(crate::Image::from_hints(&refs, "", false).is_none());
    assert!(crate::Image::from_hints(&refs, text, false).is_none());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sound_files_follow_the_same_rule() {
    let hint = BTreeMap::from([("sound-file", Value::String("/etc/passwd".into()))]);
    let refs: BTreeMap<&str, &Value> = hint.iter().map(|(k, v)| (*k, v)).collect();

    assert!(crate::Sound::from_hints(&refs, true).is_some());
    assert!(crate::Sound::from_hints(&refs, false).is_none());
}

#[test]
fn the_bus_reports_the_credentials_of_a_connection() {
    let Some(bus) = stilra_dbus::testing::TestBus::start() else {
        return;
    };
    let mut app = bus.peer();
    let serial = app
        .bus
        .send(Message::bus(
            "RequestName",
            vec![Value::String("org.example.App".into()), Value::U32(0)],
        ))
        .unwrap();
    app.reply(serial);
    let serial = app
        .bus
        .send(Message::bus(
            "GetNameOwner",
            vec![Value::String("org.example.App".into())],
        ))
        .unwrap();
    let Some(Value::String(name)) = app.reply(serial).body.pop() else {
        panic!("no owner");
    };

    let mut peers = Peers {
        link: Some(Connection::connect(bus.address()).unwrap()),
        ..Peers::default()
    };

    assert_eq!(
        peers.peer(&name),
        Some(Peer {
            pid: process::id(),
            uid: own_uid()
        })
    );
    assert!(peers.may_name_files(&name));
    assert_eq!(peers.peer(":1.9999"), None);
}
