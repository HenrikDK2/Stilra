//! The desktop's own sounds are recognised, and as loud as they were without the mark.

use super::server::{Kind, Server, connect, until};
use std::fs;
use stilra_pulse::{Identity, cue};
use stilra_test::{KillOnDrop, needs, needs::check};

/// Three seconds of silence, 48 kHz stereo.
fn wave() -> Vec<u8> {
    let data = vec![0; 48_000 * 4 * 3];
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    out.extend(48_000u32.to_le_bytes());
    out.extend((48_000u32 * 4).to_le_bytes());
    out.extend(b"\x04\0\x10\0data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// What `player` calls its stream, with its volume.
fn played(server: &Server, player: &str, marked: bool) -> (Identity, Vec<u32>) {
    let file = server.sandbox.join("sound.wav");
    fs::write(&file, wave()).unwrap();
    let mut command = server.command(player);
    if marked {
        cue::mark_own_sound(&mut command);
    }
    let mut client = connect(server);
    let _player = KillOnDrop::spawn(command.arg(&file)).unwrap();
    until(&mut client, |audio| {
        let mut streams = audio.streams.iter();
        streams.any(|stream| !stream.unsettled && stream.level() > 0)
    });
    let stream = client.snapshot.streams.remove(0);

    (stream.app, stream.volume)
}

fn assert_only_the_mark_differs(kind: Kind, label: &str, players: &[&str]) {
    let Some(server) = Server::start(kind, label) else {
        return;
    };

    for player in players {
        if !needs(label, player, check::program(player)) {
            continue;
        }
        let (plain, volume) = played(&server, player, false);
        let (marked, same_volume) = played(&server, player, true);
        assert!(!plain.own_sound && marked.own_sound, "{player}");
        // Every property by which a server picks the stored volume.
        let decides = |app: &Identity| {
            let names = [&app.id, &app.name, &app.role, &app.entry];
            names.map(Clone::clone)
        };
        assert_eq!(decides(&plain), decides(&marked), "{player}");
        assert_eq!(volume, same_volume, "{player}");
    }
}

#[test]
fn own_sounds_keep_their_volume_on_pulseaudio() {
    assert_only_the_mark_differs(Kind::PulseAudio, "own-sounds-pa", &["paplay"]);
}

#[test]
fn own_sounds_keep_their_volume_on_pipewire() {
    let kind = Kind::PipeWire { restore: true };
    assert_only_the_mark_differs(kind, "own-sounds-pw", &["paplay", "pw-play"]);
}
