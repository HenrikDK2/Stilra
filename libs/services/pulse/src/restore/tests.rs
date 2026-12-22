use super::*;
use crate::test_server::{TestServer, text};

const FIREFOX: &str = "sink-input-by-application-name:Firefox";

fn firefox() -> Identity {
    Identity {
        name: Some("Firefox".into()),
        entry: Some(FIREFOX.into()),
        ..Identity::default()
    }
}

fn stored(name: &str, volume: &[u32], device: &[u8], muted: bool) -> Vec<u8> {
    let count = volume.len() as u8;
    let mut out = [text(name), vec![TAG_CHANNEL_MAP, count]].concat();
    out.extend(1..=count);
    out.extend([TAG_VOLUME, count]);
    out.extend(volume.iter().flat_map(|level| level.to_be_bytes()));
    out.extend(device);
    boolean(&mut out, muted);
    out
}

/// Opens the list with `entries` and returns what setting Firefox to `volume` writes back.
fn written(entries: &[u8], volume: u32, muted: bool) -> Entry {
    let mut server = TestServer::ready("pulseaudio");
    server.client.watch_apps(true).unwrap();
    assert_eq!(
        server.client.set_silent(&firefox(), &[1], false).unwrap(),
        Kept::No
    );
    server.answer(READ_ENTRIES, entries);
    server.requests();
    let kept = server.client.set_silent(&firefox(), &[volume], muted);
    assert_eq!(kept.unwrap(), Kept::Yes);

    let requests = server.requests();
    let mut fields = Fields(&requests[0].1);
    assert_eq!(fields.num().unwrap(), u32::MAX);
    assert_eq!(fields.text().unwrap(), Some(MODULE));
    assert_eq!(
        (fields.num().unwrap(), fields.num().unwrap()),
        (WRITE, REPLACE)
    );
    assert!(fields.boolean().unwrap());
    super::entries(&mut fields).unwrap().remove(0)
}

#[test]
fn a_write_keeps_balance_output_and_amplification() {
    let old = stored(FIREFOX, &[40_000, 20_000], &text("headset"), false);
    let entry = written(&old, 10_000, true);
    assert_eq!(entry.volume, [10_000, 5_000]);
    assert_eq!(entry.device.as_deref(), Some("headset"));
    assert!(entry.muted);

    // Muting an app amplified to 150 % leaves it amplified.
    let loud = stored(FIREFOX, &[98_304; 2], b"N", false);
    assert_eq!(written(&loud, 98_304, true).volume, [98_304; 2]);
}

#[test]
fn an_unknown_app_gets_one_level_for_all_channels() {
    for old in [vec![], stored(FIREFOX, &[], b"N", true)] {
        let entry = written(&old, 19_660, false);
        assert_eq!(
            (entry.volume.as_slice(), entry.channels.as_slice()),
            (&[19_660][..], MONO)
        );
        assert_eq!(entry.name, FIREFOX);
    }
}

#[test]
fn only_addressable_playback_entries_are_listed() {
    let long = format!("sink-input-by-media-name:{}", "x".repeat(NAME_BYTES));
    let list: Vec<u8> = [
        FIREFOX,
        "source-output-by-application-name:Firefox",
        &long,
        "",
        "\u{7}",
    ]
    .iter()
    .flat_map(|name| stored(name, &[1], b"N", false))
    .collect();
    let kept = super::entries(&mut Fields(&list)).unwrap();
    assert_eq!(
        kept.iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        [FIREFOX]
    );

    let crowd = stored(FIREFOX, &[1], b"N", false).repeat(30_000);
    assert_eq!(
        super::entries(&mut Fields(&crowd)).unwrap().len(),
        MAX_ENTRIES
    );
}

#[test]
fn a_change_elsewhere_is_read_only_while_the_list_shows() {
    let mut server = TestServer::ready("pulseaudio");
    server.entry_event();
    assert!(server.requests().is_empty());
    server.client.watch_apps(true).unwrap();
    server.requests();
    server.entry_event();
    server.answer(READ_ENTRIES, &stored(FIREFOX, &[7], b"N", false));
    assert_eq!(
        server.client.snapshot.entries.as_ref().unwrap()[0].volume,
        [7]
    );
}
