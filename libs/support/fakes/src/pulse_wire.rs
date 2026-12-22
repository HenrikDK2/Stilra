//! Tagstruct builders of the PulseAudio native protocol that the fake serves.

pub fn number(value: u32) -> Vec<u8> {
    [b"L".as_slice(), &value.to_be_bytes()].concat()
}

pub fn string(value: &[u8]) -> Vec<u8> {
    [b"t", value, b"\0"].concat()
}

/// Sample spec: s16be, 2 channels, 48 kHz.
pub fn sample() -> Vec<u8> {
    [b"a\x03\x02".as_slice(), &48000u32.to_be_bytes()].concat()
}

/// A zero latency (usec value).
pub fn latency() -> Vec<u8> {
    [b"U".as_slice(), &[0; 8]].concat()
}

pub fn volume_pair(volume: u32) -> Vec<u8> {
    [
        b"v\x02".as_slice(),
        &volume.to_be_bytes(),
        &volume.to_be_bytes(),
    ]
    .concat()
}

/// `SERVER` facility change event the fake sends after a default-device command.
pub fn event(kind: u32, index: u32) -> Vec<u8> {
    [number(66), number(u32::MAX), number(kind), number(index)].concat()
}

/// One sink or source entry. `related_name` is an encoded string or `N`.
pub fn device(
    index: u32,
    name: &[u8],
    label: &[u8],
    (volume, muted): (u32, bool),
    related: u32,
    related_name: &[u8],
) -> Vec<u8> {
    [
        number(index),
        string(name),
        string(label),
        sample(),
        b"m\x02\x01\x02".to_vec(),
        number(7),
        volume_pair(volume),
        vec![if muted { b'1' } else { b'0' }],
        number(related),
        related_name.to_vec(),
        latency(),
        string(b"PipeWire"),
        number(0),
        b"PN".to_vec(),
        latency(),
    ]
    .concat()
}

/// A property list of texts.
pub fn properties(values: &[(&str, &str)]) -> Vec<u8> {
    let mut list = b"P".to_vec();

    for (key, value) in values {
        let size = u32::try_from(value.len() + 1).expect("small property");
        list.extend([string(key.as_bytes()), number(size)].concat());
        list.extend(
            [
                b"x".as_slice(),
                &size.to_be_bytes(),
                value.as_bytes(),
                b"\0",
            ]
            .concat(),
        );
    }
    list.push(b'N');

    list
}

/// One sink input entry without properties.
pub fn playback(index: u32, label: &[u8], volume: u32, muted: bool) -> Vec<u8> {
    stream(index, label, (volume, muted), &properties(&[]))
}

/// One sink input entry.
pub fn stream(
    index: u32,
    label: &[u8],
    (volume, muted): (u32, bool),
    properties: &[u8],
) -> Vec<u8> {
    [
        number(index),
        string(label),
        number(7),
        number(3),
        number(1),
        sample(),
        b"m\x02\x01\x02".to_vec(),
        volume_pair(volume),
        latency(),
        latency(),
        string(b"auto"),
        string(b"PipeWire"),
        vec![if muted { b'1' } else { b'0' }],
        properties.to_vec(),
    ]
    .concat()
}

/// Frame a packet: length, control channel `0xFFFFFFFF`, zero offsets and flags.
pub fn frame(payload: &[u8]) -> Vec<u8> {
    let length = u32::try_from(payload.len()).expect("small packet");

    [
        length.to_be_bytes().as_slice(),
        &u32::MAX.to_be_bytes(),
        &[0; 12],
        payload,
    ]
    .concat()
}
