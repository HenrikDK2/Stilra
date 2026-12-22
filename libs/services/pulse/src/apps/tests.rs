use super::*;
use crate::{
    restore,
    test_server::{TestServer, client_entry, stream_entry},
};

#[test]
fn names_are_one_short_line_whatever_the_app_sends() {
    let mut app = Identity::default();
    app.read(APPLICATION_NAME_KEY, Some("Fire\nfox\u{1b}[31m"));
    app.read(APPLICATION_BINARY_KEY, Some(&"é".repeat(1 << 20)));
    app.read(APPLICATION_ICON_KEY, Some("\t \n"));
    app.read(APPLICATION_PID_KEY, Some("-4"));
    app.read(
        RESTORE_KEY,
        Some(&format!("sink-input-by-media-name:{}", "a".repeat(400))),
    );

    assert_eq!(app.name.as_deref(), Some("Fire fox [31m"));
    assert_eq!(app.binary.unwrap().len(), NAME_BYTES);
    assert_eq!((app.icon, app.pid), (None, None));
    // Cut short it would name another entry.
    assert_eq!(app.entry, None);
}

#[test]
fn clients_are_followed_only_while_someone_looks() {
    let mut server = TestServer::ready("pulseaudio");
    let client = &mut server.client;
    assert!(client.snapshot.clients.is_empty());

    client.watch_apps(true).unwrap();
    let asked = server.requests();
    assert!(asked.contains(&(SUBSCRIBE, number_of(SUBSCRIBE_MASK | SUBSCRIBE_CLIENTS))));
    server.answer(CLIENTS, &client_entry(4, "Firefox"));
    assert_eq!(
        server.client.snapshot.clients[0].app.name.as_deref(),
        Some("Firefox")
    );

    // Only the client that an event names is read, and one that left is dropped unasked.
    server.event(5, 9);
    assert_eq!(server.requests(), [(CLIENT, number_of(9))]);
    server.answer(CLIENT, &client_entry(9, "Spotify"));
    server.event(0x15, 9);
    server.requests();
    server.answer(CLIENT, &client_entry(9, "Spotify 2"));
    let names = |server: &TestServer| -> Vec<Option<String>> {
        let clients = server.client.snapshot.clients.iter();
        clients.map(|client| client.app.name.clone()).collect()
    };
    assert_eq!(
        names(&server),
        [Some("Firefox".into()), Some("Spotify 2".into())]
    );
    server.event(0x25, 4);
    assert!(server.requests().is_empty());
    assert_eq!(names(&server), [Some("Spotify 2".into())]);
    // It left before the answer.
    server.event(5, 11);
    server.requests();
    server.refuse(CLIENT);
    assert!(server.client.snapshot.available);

    server.client.watch_apps(false).unwrap();
    assert!(server.client.snapshot.clients.is_empty());
    assert!(
        server
            .requests()
            .contains(&(SUBSCRIBE, number_of(SUBSCRIBE_MASK)))
    );
    server.event(5, 10);
    assert!(server.requests().is_empty(), "a closed list asks nothing");
}

#[test]
fn a_server_without_extension_or_clients_stays_connected() {
    let mut server = TestServer::ready("pulseaudio");
    server.client.watch_apps(true).unwrap();
    server.requests();
    server.refuse(restore::READ_ENTRIES);
    server.refuse(CLIENTS);

    assert_eq!(server.client.snapshot.entries, Some(vec![]));
    assert!(server.client.snapshot.available);
}

#[test]
fn asking_before_the_handshake_ends_watches_after_it() {
    let mut server = TestServer::connected();
    server.client.watch_apps(true).unwrap();
    server.handshake("pulseaudio");
    assert!(
        server
            .requests()
            .iter()
            .any(|(command, _)| *command == CLIENTS)
    );
}

#[test]
fn damaged_lists_never_panic_or_grow_without_bound() {
    let entry = [
        crate::test_server::text("sink-input-by-application-name:Firefox"),
        b"m\x02\x01\x02v\x02\0\0\x80\0\0\0\x80\0N0".to_vec(),
    ]
    .concat();
    let samples = [
        client_entry(4, "Firefox"),
        stream_entry(7, "Firefox", &[1, 2], false, &[]),
        entry,
    ];
    let samples: Vec<&[u8]> = samples.iter().map(Vec::as_slice).collect();
    stilra_test::robustness("pulse app lists", &samples, |bytes| {
        let _ = clients(&mut Fields(bytes));
        let _ = crate::snapshot::sink_inputs(&mut Fields(bytes));
        let _ = restore::entries(&mut Fields(bytes));
    });

    let crowd = client_entry(4, "Firefox").repeat(20_000);
    assert_eq!(clients(&mut Fields(&crowd)).unwrap().len(), MAX_CLIENTS);
}

#[test]
fn a_new_pipewire_stream_reads_zero_until_its_level_arrives() {
    let mut server = TestServer::ready("PulseAudio (on PipeWire 1.6.11)");
    let list = |level| stream_entry(7, "Firefox", &[level, level], false, &[]);
    for (level, unsettled) in [(0, true), (0, false), (900, false)] {
        server.event(2, 7);
        server.requests();
        server.answer(crate::STREAMS, &list(level));
        let stream = &server.client.snapshot.streams[0];
        assert_eq!((stream.level(), stream.unsettled), (level, unsettled));
    }
}

fn number_of(value: u32) -> Vec<u8> {
    let mut out = vec![];
    number(&mut out, value);
    out
}

#[test]
fn pipewire_entries_follow_the_session_manager_and_pulseaudio_the_role() {
    let role = [
        ("media.role", "music"),
        ("module-stream-restore.id", "sink-input-by-media-role:music"),
    ];
    let event = [
        ("media.role", "event"),
        ("module-stream-restore.id", "sink-input-by-media-role:event"),
    ];
    for (package, extra, entry) in [
        ("pulseaudio", role, "sink-input-by-media-role:music"),
        (
            "PulseAudio (on PipeWire 1.6.11)",
            role,
            "sink-input-by-application-name:mpv",
        ),
        (
            "PulseAudio (on PipeWire 1.6.11)",
            event,
            "sink-input-by-media-role:event",
        ),
    ] {
        let mut server = TestServer::ready(package);
        server.event(2, 7);
        server.answer(
            crate::STREAMS,
            &stream_entry(7, "mpv", &[1, 1], false, &extra),
        );
        let app = &server.client.snapshot.streams[0].app;
        assert_eq!(app.entry.as_deref(), Some(entry), "{package}");
    }
}
