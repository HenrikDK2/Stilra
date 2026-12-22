//! The level of a silent application against the real sound servers: the first samples of its
//! first stream already have it.
//!
//! Each case starts a private server with a null sink, sets a level for an application that has
//! no stream, then lets `pacat` play a constant signal under that name while `parec` records
//! the sink. A loud first buffer shows up as a loud sample.
//!
//! Precondition: the programs of `server::Kind::programs` on PATH (the dev shell has them);
//! otherwise the case prints `skipped:` and passes.

mod own_sounds;
mod server;

use server::*;
use std::{fs, path::Path};
use stilra_pulse::{AudioCommand, Session, SessionEvent, volume_raw};
use stilra_sys::event::wait_readable;
use stilra_test::{KillOnDrop, needs, needs::check};

fn assert_first_samples(kind: Kind, label: &str) {
    let Some(server) = Server::start(kind, label) else {
        return;
    };
    let mut client = connect(&server);
    store(&server, &mut client, &identity("Firefox"), 30, false);
    store(&server, &mut client, &identity("Muted"), 80, true);

    let loudest = first_stream(&server, "Firefox").into_iter().max().unwrap();
    assert!(
        loudest.abs_diff(AT_THIRTY) <= SLACK.unsigned_abs(),
        "loudest sample {loudest}, expected {AT_THIRTY} from the first one on"
    );

    // An app nobody touched is as loud as its signal, so the recording can tell.
    let other = first_stream(&server, "Other").into_iter().max().unwrap();
    assert!(
        other.abs_diff(LOUD) <= SLACK.unsigned_abs(),
        "untouched app at {other}"
    );

    // Muted while silent: not one sample gets out.
    let file = server.sandbox.join("muted.raw");
    let _recorder = server.record(&file);
    poll_until("the recording to run", || samples(&file).len() > 4_800);
    let _player = server.play("Muted", 2);
    until(&mut client, |audio| {
        stream(audio, "Muted").is_some_and(|stream| stream.muted)
    });
    let started = samples(&file).len();
    poll_until("a second of the muted app", || {
        samples(&file).len() > started + 96_000
    });
    assert_eq!(samples(&file).into_iter().max(), Some(0));
}

#[test]
fn pulseaudio_starts_the_first_stream_at_the_chosen_level() {
    assert_first_samples(Kind::PulseAudio, "pulse-first-pa");
}

#[test]
fn pipewire_starts_the_first_stream_at_the_chosen_level() {
    assert_first_samples(Kind::PipeWire { restore: true }, "pulse-first-pw");
}

#[test]
fn pipewire_without_stream_restore_never_answers_and_takes_the_level_on_the_stream() {
    let Some(server) = Server::start(Kind::PipeWire { restore: false }, "pulse-first-off") else {
        return;
    };
    let mut client = connect(&server);
    let mut session = Session::connect(&server.runtime().join("pipewire-0")).unwrap();
    session.read(&identity("Other")).unwrap();
    session
        .write(&identity("Firefox"), &[volume_raw(30)], false)
        .unwrap();
    while wait_readable(session.fd(), std::time::Duration::from_millis(400)).unwrap() {
        session.dispatch().unwrap();
    }
    assert!(!session.idle() && session.take_events().is_empty());
    session.finish(false).unwrap();
    assert!(session.idle(), "nothing stays behind when the list closes");

    let _player = server.play("Firefox", 2);
    until(&mut client, |audio| stream(audio, "Firefox").is_some());
    let index = stream(&client.snapshot, "Firefox").unwrap().index;
    let volume = &[volume_raw(30)];
    client
        .command(AudioCommand::StreamLevel { index, volume })
        .unwrap();
    until(&mut client, |audio| {
        stream(audio, "Firefox").is_some_and(|stream| stream.percent() == 30)
    });
}

#[test]
fn pipewire_keeps_the_level_of_many_apps_changed_at_once() {
    let Some(server) = Server::start(Kind::PipeWire { restore: true }, "pulse-many") else {
        return;
    };
    let mut client = connect(&server);
    let mut session = Session::connect(&server.runtime().join("pipewire-0")).unwrap();
    // Mono, stereo and surround streams, as the last stream's channel count is not known.
    let apps: Vec<(String, u8)> = (0..12)
        .map(|number| (format!("App{number}"), [1, 2, 6][number % 3]))
        .collect();

    for (app, _) in &apps {
        // The last of several changes counts.
        for percent in [90, 60, 30] {
            let volume = [volume_raw(percent)];
            assert!(session.write(&identity(app), &volume, false).unwrap());
        }
    }
    assert_eq!(answers(&mut session).len(), apps.len());

    // A reading gives the same, and full level for an app that never played.
    for (app, percent) in [("App0", 30), ("Never", 100)] {
        assert!(session.read(&identity(app)).unwrap());
        let events = answers(&mut session);
        let [SessionEvent::Level { volume, muted, .. }] = events.as_slice() else {
            panic!("{app}: {events:?}");
        };
        assert!(
            volume
                .iter()
                .all(|at| at.abs_diff(volume_raw(percent)) <= 1)
        );
        assert!(!muted);
    }

    let _players: Vec<_> = apps
        .iter()
        .map(|(app, channels)| server.play(app, *channels))
        .collect();
    until(&mut client, |audio| {
        apps.iter()
            .all(|(app, _)| stream(audio, app).is_some_and(|at| at.level() > 0))
    });

    for (app, channels) in &apps {
        let volume = &stream(&client.snapshot, app).unwrap().volume;
        assert_eq!(volume.len(), usize::from(*channels));
        assert!(
            volume.iter().all(|at| at.abs_diff(volume_raw(30)) <= 1),
            "{app} on {channels} channels: {volume:?}"
        );
    }
}

/// Changes of the output and links that `pw-mon` saw since `from`.
fn output_events(log: &Path, from: usize) -> usize {
    let bytes = fs::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes[from.min(bytes.len())..]).into_owned();
    let of_output =
        |line: &&str| line.contains("node.name = \"null\"") || line.contains("Interface:Link");

    text.lines().filter(of_output).count()
}

#[test]
fn storing_and_reading_a_level_leaves_a_sleeping_output_alone() {
    let label = "pulse-sleep";
    let Some(server) = Server::start(Kind::PipeWire { restore: true }, label) else {
        return;
    };
    if !needs(label, "pw-mon", check::program("pw-mon")) {
        return;
    }
    let mut client = connect(&server);
    let output = client.snapshot.default_name.clone();
    let log = server.sandbox.join("monitor");
    let file = fs::File::create(&log).unwrap();
    let _monitor =
        KillOnDrop::spawn(server.command("pw-mon").arg("--no-colors").stdout(file)).unwrap();
    let size = || fs::metadata(&log).map_or(0, |data| data.len() as usize);
    poll_until("the first listing", || output_events(&log, 0) > 0);
    let quiet = std::time::Duration::from_millis(300);
    std::thread::sleep(quiet);

    let before = size();
    store(&server, &mut client, &identity("Firefox"), 30, true);
    let mut session = Session::connect(&server.runtime().join("pipewire-0")).unwrap();
    session.read(&identity("Firefox")).unwrap();
    assert_eq!(answers(&mut session).len(), 1);
    std::thread::sleep(quiet);
    assert!(size() > before, "the monitor saw the streams themselves");
    assert_eq!(
        output_events(&log, before),
        0,
        "no link and no change of the output"
    );
    assert_eq!(client.snapshot.default_name, output);
    assert!(
        client.snapshot.streams.is_empty(),
        "no mixer lists the streams"
    );

    // The same log does show what a playing app does to the output.
    let _player = server.play("Other", 2);
    poll_until("the output to wake", || output_events(&log, before) > 0);
}
