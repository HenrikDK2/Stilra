use super::*;
use crate::Kept;
use crate::test_server::{TestServer, stream_entry};

fn app(name: &str) -> Identity {
    Identity {
        name: Some(name.into()),
        entry: Some(format!("sink-input-by-application-name:{name}")),
        ..Identity::default()
    }
}

fn open() -> TestServer {
    let mut server = TestServer::ready("PulseAudio (on PipeWire 1.6.11)");
    server.client.watch_apps(true).unwrap();
    server.requests();
    server
}

fn created(server: &mut TestServer) {
    let mut reply = vec![];
    for value in [2, 40, 0] {
        number(&mut reply, value);
    }
    server.answer(CREATE_STREAM, &reply);
}

/// The server took the last write and is asked for the list.
fn written(server: &mut TestServer) {
    server.answer(CARRIER_WRITTEN, &[]);
    assert_eq!(commands(server), [STREAMS]);
}

/// The server lists the carrier at `level` beside a real stream.
fn listed(server: &mut TestServer, level: u32, muted: bool) {
    let carrier = stream_entry(
        40,
        "Firefox",
        &[level; CHANNELS],
        muted,
        &[(CARRIER_KEY, "1")],
    );
    let other = stream_entry(7, "Music", &[5; 2], false, &[]);
    server.answer(STREAMS, &[carrier, other].concat());
    let shown = &server.client.snapshot.streams;
    assert_eq!(shown.len(), 1, "the carrier is not an app");
    assert_eq!(shown[0].app.name.as_deref(), Some("Music"));
}

fn commands(server: &mut TestServer) -> Vec<u32> {
    let requests = server.requests();
    requests.into_iter().map(|(command, _)| command).collect()
}

const SET: [u32; 2] = [SET_STREAM_VOLUME, SET_STREAM_MUTE];

#[test]
fn one_carrier_serves_a_whole_drag_and_closes_with_the_list() {
    let mut server = open();
    for volume in [100, 200, 300] {
        let kept = server.client.set_silent(&app("Firefox"), &[volume], false);
        assert_eq!(kept.unwrap(), Kept::Unsure);
    }
    assert_eq!(commands(&mut server), [CREATE_STREAM]);
    created(&mut server);
    assert_eq!(commands(&mut server), SET);
    written(&mut server);
    // The stored level came first; the chosen one is written again.
    listed(&mut server, 65_536, false);
    assert_eq!(commands(&mut server), SET);
    written(&mut server);
    listed(&mut server, 301, false);
    assert!(commands(&mut server).is_empty());

    server
        .client
        .set_silent(&app("Firefox"), &[400], true)
        .unwrap();
    assert_eq!(commands(&mut server), SET);
    server.client.watch_apps(false).unwrap();
    assert!(
        !commands(&mut server).contains(&DELETE_STREAM),
        "400 is not stored yet"
    );
    written(&mut server);
    listed(&mut server, 400, true);
    assert_eq!(commands(&mut server), [CREATE_STREAM], "the twin");
    created(&mut server);
    assert_eq!(commands(&mut server), [DELETE_STREAM, STREAMS]);
    // The stored level landed late and overruled the chosen one.
    listed(&mut server, 65_536, false);
    assert_eq!(commands(&mut server), SET);
    written(&mut server);
    listed(&mut server, 400, true);
    assert_eq!(commands(&mut server), [CREATE_STREAM]);
    created(&mut server);
    commands(&mut server);
    listed(&mut server, 400, true);
    assert_eq!(commands(&mut server), [DELETE_STREAM]);
}

#[test]
fn a_second_app_waits_for_the_first_and_keeps_its_latest_level() {
    let mut server = open();
    server
        .client
        .set_silent(&app("Firefox"), &[100], false)
        .unwrap();
    for volume in [500, 600] {
        server
            .client
            .set_silent(&app("Spotify"), &[volume], false)
            .unwrap();
    }
    created(&mut server);
    commands(&mut server);
    written(&mut server);
    listed(&mut server, 100, false);
    assert_eq!(commands(&mut server), [CREATE_STREAM], "the twin");
    // Firefox again, while its first carrier closes.
    server
        .client
        .set_silent(&app("Firefox"), &[700], false)
        .unwrap();
    created(&mut server);
    assert_eq!(commands(&mut server), [DELETE_STREAM, STREAMS]);
    listed(&mut server, 100, false);
    let requests = server.requests();
    assert_eq!(
        (requests[0].0, requests[1].0),
        (DELETE_STREAM, CREATE_STREAM)
    );
    let body = &requests[1].1;
    let holds = |part: &[u8]| body.windows(part.len()).any(|window| window == part);
    assert!(holds(b"Spotify") && holds(&600u32.to_be_bytes()) && !holds(b"Firefox"));
}

#[test]
fn a_refused_or_overruled_carrier_ends_without_a_loop() {
    let mut server = open();
    server
        .client
        .set_silent(&app("Firefox"), &[100], false)
        .unwrap();
    server.refuse(CREATE_STREAM);
    assert!(server.client.snapshot.available);

    server
        .client
        .set_silent(&app("Firefox"), &[100], false)
        .unwrap();
    created(&mut server);
    let mut writes = 0;
    while !commands(&mut server).contains(&DELETE_STREAM) {
        written(&mut server);
        // Lists for other streams in between do not count as an answer.
        listed(&mut server, 9_999, false);
        writes += 1;
        assert!(
            writes < 20,
            "writes forever against a server that keeps another level"
        );
    }

    server
        .client
        .set_silent(&app("Firefox"), &[100], false)
        .unwrap();
    created(&mut server);
    commands(&mut server);
    server.refuse(CARRIER_WRITTEN);
    assert_eq!(commands(&mut server), [DELETE_STREAM]);
}

#[test]
fn an_app_without_a_name_is_left_to_its_first_stream() {
    let mut server = open();
    let nameless = Identity {
        entry: Some("sink-input-by-media-name:Playback".into()),
        ..Identity::default()
    };
    assert_eq!(
        server.client.set_silent(&nameless, &[100], false).unwrap(),
        Kept::No
    );
    assert!(commands(&mut server).is_empty());
}

#[test]
fn balance_reaches_the_carrier_and_new_channels_are_as_loud_as_the_loudest() {
    assert_eq!(carried(&[10, 40]), [10, 40, 40, 40, 40, 40, 40, 40]);
    assert_eq!(carried(&[7]), [7; CHANNELS]);
    assert_eq!(carried(&[]), [0; CHANNELS]);
    assert_eq!(carried(&[3; 32]), [3; CHANNELS]);
}
