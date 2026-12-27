use super::MAX_ROWS;
use crate::Endpoint;
use crate::apps::Running;
use crate::apps::tests::{FULL, List, THIRTY, UNKNOWN, app, client, stream};

#[test]
fn only_apps_that_can_play_are_listed() {
    let mut list = List::open(vec![]);
    let quiet = |name: &str| Running {
        plays: false,
        ..app(name)
    };
    list.run(vec![quiet("Files"), quiet("Editor"), quiet("Mixer")]);
    assert!(list.rows().is_empty());

    // Evidence: a sound client now, or a stream once.
    list.audio.clients = vec![client(3, "Editor"), client(4, "WirePlumber")];
    list.play(vec![stream(9, "Mixer", THIRTY)]);
    list.play(vec![]);
    let mut names: Vec<_> = list.rows().iter().map(|row| row.0).collect();
    names.sort_unstable();
    assert_eq!(names, ["Editor", "Mixer"]);
}

#[test]
fn a_player_without_a_window_stays_while_it_is_connected() {
    let mut list = List::open(vec![stream(9, "mpd", THIRTY)]);
    list.audio.clients = vec![client(3, "mpd")];
    list.play(vec![]);
    assert!(list.rows().contains(&("mpd", None, 30)));
    list.audio.clients.clear();
    list.play(vec![]);
    assert!(!list.rows().iter().any(|row| row.0 == "mpd"));
}

#[test]
fn event_sounds_are_not_applications() {
    let mut chime = stream(9, "Mail", FULL);
    chime.app.role = Some("event".into());
    let mut cue = stream(10, "paplay", FULL);
    cue.app.own_sound = true;
    let list = List::open(vec![chime, cue]);
    assert!(list.rows().iter().all(|row| row.1.is_none()));
    assert!(list.apps.memory.apps.is_empty());
}

#[test]
fn electron_apps_are_listed_by_program_and_share_no_write() {
    let electron = |index, binary: &str| {
        let mut stream = stream(index, "Chromium", THIRTY);
        stream.app.binary = Some(binary.into());
        stream
    };
    let list = List::open(vec![electron(7, "Discord"), electron(8, ".teams-wrapped")]);
    let labels: Vec<_> = list.rows().iter().map(|row| row.0).collect();
    assert_eq!(labels[..2], ["Discord", "teams"]);
    assert!(list.apps.memory.shared(&list.apps.memory.apps[0]));
}

#[test]
fn hundreds_of_apps_stay_bounded() {
    let crowd: Vec<Endpoint> = (0..2_000)
        .map(|n| stream(n, &format!("App{n}"), 1))
        .collect();
    let mut list = List::open(crowd);
    assert_eq!(list.apps.rows.len(), MAX_ROWS);
    assert!(list.rows().iter().all(|row| row.1.is_some()));
    list.run((0..500).map(|n| app(&format!("Window{n}"))).collect());
    assert_eq!(list.apps.rows.len(), MAX_ROWS);
}

#[test]
fn several_streams_of_an_app_keep_a_slider_each() {
    let two = vec![stream(7, "Firefox", THIRTY), stream(8, "Firefox", FULL)];
    let mut list = List::open(two);
    assert_eq!(
        list.rows(),
        [
            ("Firefox", Some(7), 30),
            ("Firefox", Some(8), 100),
            ("Spotify", None, 100)
        ]
    );
    // The app keeps one row for as long as it runs.
    list.play(vec![stream(8, "Firefox", FULL)]);
    assert_eq!(
        list.rows(),
        [("Firefox", Some(8), 100), ("Spotify", None, 100)]
    );
    list.play(vec![]);
    assert_eq!(list.rows()[0], ("Firefox", None, 100));
}

#[test]
fn the_list_opens_with_who_plays_first_and_keeps_its_order() {
    let mut list = List::open(vec![stream(7, "Spotify", THIRTY)]);
    assert_eq!(
        list.rows(),
        [("Spotify", Some(7), 30), ("Firefox", None, 100)]
    );
    let (spotify, firefox) = (list.id("Spotify"), list.id("Firefox"));

    // Firefox starts and Spotify stops: same rows, same places, same identity.
    list.play(vec![stream(9, "Firefox", FULL)]);
    assert_eq!(
        list.rows(),
        [("Spotify", None, 30), ("Firefox", Some(9), 100)]
    );
    assert_eq!((list.id("Spotify"), list.id("Firefox")), (spotify, firefox));

    // A new app follows at the end, and one that quit goes.
    list.run(vec![app("Firefox"), app("Amberol")]);
    assert_eq!(
        list.rows(),
        [("Firefox", Some(9), 100), ("Amberol", None, UNKNOWN)]
    );
    assert_eq!(list.id("Firefox"), firefox);
}

#[test]
fn removed_stream_id_never_controls_survivor() {
    let mut list = List::open(vec![
        stream(7, "Firefox", THIRTY),
        stream(8, "Firefox", FULL),
    ]);
    let first = list.apps.rows[0].id;
    let second = list.apps.rows[1].id;
    list.play(vec![stream(8, "Firefox", FULL)]);
    assert_eq!(list.apps.set(first, Some(500), None), None);
    assert_eq!(
        list.apps.set(second, Some(500), None),
        Some(crate::apps::Change::Stream(8))
    );
}
#[test]
fn new_stream_displaces_silent_row_at_capacity() {
    let mut list = List::open(vec![]);
    list.run((0..MAX_ROWS).map(|i| app(&format!("App{i}"))).collect());
    assert_eq!(list.apps.rows.len(), MAX_ROWS);
    list.play(vec![stream(7, "Player", THIRTY)]);
    assert!(list.apps.rows.iter().any(|row| row.stream == Some(7)));
    assert_eq!(list.apps.rows.len(), MAX_ROWS);
}

#[test]
fn silent_rows_never_extend_an_overfull_stream_list() {
    let mut list = List::open(
        (0..=MAX_ROWS as u32)
            .map(|id| stream(id, "Radio", FULL))
            .collect(),
    );
    let mut active = list.apps.rows.clone();
    assert_eq!(active.len(), MAX_ROWS);
    let mut extra = active[0].clone();
    extra.stream = Some(MAX_ROWS as u32);
    active.push(extra);
    let before = active.clone();
    list.apps
        .add_silent(&list.audio, &super::super::owner::Proc, &mut active);
    assert_eq!(active, before);

    list.apps.running.clear();
    list.play(vec![stream(77, "Music", FULL)]);
    list.audio.clients = vec![client(7, "Music")];
    list.play(vec![]);
    assert!(list.rows().iter().any(|row| row.0 == "Music"));
    list.apps
        .add_silent(&list.audio, &super::super::owner::Proc, &mut active);
    assert_eq!(active, before);
}
