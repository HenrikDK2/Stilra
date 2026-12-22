use super::{
    AudioCommand, Client, Endpoint, INPUTS, OUTPUTS,
    snapshot::{scaled, spread},
    wire::{self, TAG_FALSE, TAG_NULL, TAG_TRUE, number, string},
};

use std::io;

const SET_SINK_VOLUME: u32 = 36;
pub(super) const SET_STREAM_VOLUME: u32 = 37;
const SET_SOURCE_VOLUME: u32 = 38;
const SET_SINK_MUTE: u32 = 39;
pub(super) const SET_SOURCE_MUTE: u32 = 40;
const SET_DEFAULT_SINK: u32 = 44;
const SET_DEFAULT_SOURCE: u32 = 45;
pub(super) const SET_STREAM_MUTE: u32 = 69;

impl Client {
    pub fn command(&mut self, cmd: AudioCommand) -> io::Result<()> {
        if !self.snapshot.available {
            return Err(io::ErrorKind::NotConnected.into());
        }

        let (command, args) = match cmd {
            AudioCommand::Default(name) => {
                default_request(&self.snapshot.outputs, name, SET_DEFAULT_SINK)?
            }
            AudioCommand::DefaultSource(name) => {
                default_request(&self.snapshot.inputs, name, SET_DEFAULT_SOURCE)?
            }
            AudioCommand::Mute(mute) => self.device_request(None, DeviceChange::Mute(mute))?,
            AudioCommand::Volume(volume) => {
                self.device_request(None, DeviceChange::Volume(volume))?
            }
            AudioCommand::SourceVolume { index, volume } => {
                self.device_request(Some(index), DeviceChange::Volume(volume))?
            }
            AudioCommand::SourceMute { index, mute } => {
                self.device_request(Some(index), DeviceChange::Mute(mute))?
            }
            AudioCommand::StreamVolume { index, volume } => {
                let stream = self.stream(index)?;
                // The app's own balance stays.
                stream_volume(index, &scaled(&stream.volume, volume))
            }
            AudioCommand::StreamLevel { index, volume } => {
                let channels = self.stream(index)?.volume.len();
                let volume: Vec<u32> = spread(volume).take(channels).collect();
                stream_volume(index, &volume)
            }
            AudioCommand::StreamMute { index, mute } => self.stream_mute_request(index, mute)?,
        };

        self.wire.send(command, &args)?;

        if let AudioCommand::SourceVolume { index, volume } = cmd {
            if let Some(source) = self.snapshot.inputs.iter_mut().find(|s| s.index == index) {
                source.volume.fill(volume);
            }
            self.request(INPUTS, &[])?;
        }

        // The next key or wheel notch can arrive before Pulse reports this
        // change. Start it at the requested level, then read back the sink
        // even if the server clamps or rejects the write without an event.
        if matches!(cmd, AudioCommand::Volume(_) | AudioCommand::Mute(_)) {
            let snapshot = &mut self.snapshot;
            if let Some(sink) = snapshot
                .outputs
                .iter_mut()
                .find(|sink| Some(&sink.name) == snapshot.default_name.as_ref())
            {
                match cmd {
                    AudioCommand::Volume(volume) => sink.volume.fill(volume),
                    AudioCommand::Mute(mute) => sink.muted = mute,
                    _ => {}
                }
            }

            self.request(OUTPUTS, &[])?;
        }

        Ok(())
    }

    pub(super) fn device_request(
        &self,
        source: Option<u32>,
        change: DeviceChange,
    ) -> io::Result<(u32, Vec<u8>)> {
        let device = match source {
            Some(index) => self
                .snapshot
                .inputs
                .iter()
                .find(|input| input.index == index),
            None => self.snapshot.default_sink(),
        }
        .ok_or(io::ErrorKind::NotFound)?;

        let mut args = vec![];
        number(&mut args, device.index);
        args.push(TAG_NULL);

        let command = match change {
            DeviceChange::Volume(volume) => {
                push_volume(&mut args, device, volume);

                if source.is_some() {
                    SET_SOURCE_VOLUME
                } else {
                    SET_SINK_VOLUME
                }
            }
            DeviceChange::Mute(mute) => {
                args.push(if mute { TAG_TRUE } else { TAG_FALSE });

                if source.is_some() {
                    SET_SOURCE_MUTE
                } else {
                    SET_SINK_MUTE
                }
            }
        };

        Ok((command, args))
    }

    fn stream_mute_request(&self, index: u32, mute: bool) -> io::Result<(u32, Vec<u8>)> {
        self.stream(index)?;

        let mut args = vec![];
        number(&mut args, index);
        args.push(if mute { TAG_TRUE } else { TAG_FALSE });

        Ok((SET_STREAM_MUTE, args))
    }

    fn stream(&self, index: u32) -> io::Result<&Endpoint> {
        self.snapshot
            .streams
            .iter()
            .find(|stream| stream.index == index)
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

fn stream_volume(index: u32, volume: &[u32]) -> (u32, Vec<u8>) {
    let mut args = vec![];
    number(&mut args, index);
    push_channels(&mut args, volume);

    (SET_STREAM_VOLUME, args)
}

pub(super) enum DeviceChange {
    Volume(u32),
    Mute(bool),
}

fn default_request(devices: &[Endpoint], name: &str, command: u32) -> io::Result<(u32, Vec<u8>)> {
    if !devices.iter().any(|device| device.name == name) {
        return Err(io::ErrorKind::NotFound.into());
    }

    let mut args = vec![];
    string(&mut args, name);

    Ok((command, args))
}

/// Appends a volume tag with `volume` for every channel of `endpoint`.
fn push_volume(args: &mut Vec<u8>, endpoint: &Endpoint, volume: u32) {
    push_channels(args, &vec![volume; endpoint.volume.len()]);
}

fn push_channels(args: &mut Vec<u8>, volume: &[u32]) {
    args.push(wire::TAG_VOLUME);
    args.push(volume.len() as u8);
    args.extend(volume.iter().flat_map(|level| level.to_be_bytes()));
}

#[test]
fn source_volume_uses_requested_level_until_the_latest_readback() {
    use super::{Audio, Wire};
    let (socket, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
    let mut client = Client {
        wire: Wire::new(socket).unwrap(),
        pending: Default::default(),
        source_mute: Default::default(),
        apps: Default::default(),
        prime: Default::default(),
        initialized: super::INIT_ALL,
        snapshot: Audio {
            available: true,
            inputs: [1, 2]
                .into_iter()
                .map(|index| Endpoint {
                    index,
                    volume: vec![10, 10],
                    ..Endpoint::default()
                })
                .collect(),
            ..Audio::default()
        },
    };
    client.request(INPUTS, &[]).unwrap();
    let old = *client.pending.keys().next().unwrap();
    client.request(OUTPUTS, &[]).unwrap();
    for volume in [11, 12] {
        client
            .command(AudioCommand::SourceVolume { index: 1, volume })
            .unwrap();
        assert_eq!(client.snapshot.inputs[0].volume, [volume; 2]);
        assert_eq!(client.snapshot.inputs[1].volume, [10; 2]);
        assert!(!client.pending.contains_key(&old));
        assert_eq!(client.pending.len(), 2);
    }
    assert!(
        client
            .command(AudioCommand::SourceVolume {
                index: 3,
                volume: 0
            })
            .is_err()
    );
    assert_eq!(client.snapshot.inputs[0].volume, [12; 2]);
    client
        .handle_reply(INPUTS, &mut super::Fields(&[]))
        .unwrap();
    assert!(client.snapshot.inputs.is_empty());
}
