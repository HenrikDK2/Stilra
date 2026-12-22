//! Pulse fake configuration and the device lists it reports.

use crate::pulse_apps::Apps;
use crate::pulse_wire::{device, number, playback, sample, string};

/// The microphone the server offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mic {
    /// No source list: only the monitor.
    #[default]
    Absent,
    Live,
    /// `WM_TEST_PANEL_MIC_MUTED=yes`.
    Muted,
}

/// How the server is set up, mirroring the Python flags and environment.
#[derive(Clone, Debug, Default)]
pub struct Config {
    pub mic: Mic,
    pub dashboard: bool,
    pub device_list: bool,
    /// `WM_TEST_PANEL_AUDIO_PREVIEW`: `long-names`, `four-outputs`, `silent`, `usb` or any other
    /// non-empty value for the preview volumes.
    pub preview: Option<String>,
}

impl Config {
    /// Read the preview and muted settings from the environment as the cases set them.
    pub fn from_env(microphone: bool, dashboard: bool, device_list: bool) -> Self {
        let preview = std::env::var("WM_TEST_PANEL_AUDIO_PREVIEW")
            .ok()
            .filter(|value| !value.is_empty());
        let muted = std::env::var("WM_TEST_PANEL_MIC_MUTED").as_deref() == Ok("yes");

        let mic = match (microphone, muted) {
            (false, _) => Mic::Absent,
            (true, false) => Mic::Live,
            (true, true) => Mic::Muted,
        };

        Self {
            mic,
            dashboard,
            device_list: device_list || preview.as_deref() == Some("four-outputs"),
            preview,
        }
    }

    pub fn microphone(&self) -> bool {
        self.mic != Mic::Absent
    }

    fn long_names(&self) -> bool {
        self.preview.as_deref() == Some("long-names")
    }
}

/// Live server state the commands change.
pub struct State {
    pub config: Config,
    pub volume: u32,
    pub sink_muted: bool,
    pub default_source: Vec<u8>,
    pub stream_volume: u32,
    pub stream_muted: bool,
    pub muted: bool,
    pub source_writes: u32,
    pub apps: Apps,
}

impl State {
    pub fn new(config: Config) -> Self {
        let default_source: &[u8] = if config.device_list {
            b"monitor"
        } else if matches!(config.preview.as_deref(), Some("usb" | "long-names")) {
            b"usb-mic"
        } else {
            b"mic"
        };

        Self {
            volume: 32768,
            sink_muted: false,
            default_source: default_source.into(),
            stream_volume: 32768,
            stream_muted: false,
            muted: config.mic == Mic::Muted,
            source_writes: 0,
            apps: Apps::default(),
            config,
        }
    }

    pub fn server_info(&self) -> Vec<u8> {
        let sink: &[u8] = if self.config.long_names() {
            b"fiio"
        } else {
            b"analog"
        };

        let source = if self.config.microphone() {
            string(&self.default_source)
        } else {
            b"N".to_vec()
        };
        let package: &[u8] = if self.apps.pipewire {
            b"PulseAudio (on PipeWire 1.6.11)"
        } else {
            b"Journey"
        };
        let names = [package, b"1", b"user", b"host"].map(string);

        [names.concat(), sample(), string(sink), source, number(335)].concat()
    }

    pub fn sinks(&self) -> Vec<u8> {
        let config = &self.config;
        let monitor = string(b"monitor");
        let speakers = |label: &[u8]| {
            device(
                1,
                b"analog",
                label,
                (self.volume, self.sink_muted),
                8,
                &monitor,
            )
        };

        if !config.dashboard {
            return speakers(b"Speakers");
        }

        let extra = |index: u32, name: &[u8], label: &[u8], volume: u32| {
            let related = string(&[name, b"-monitor"].concat());
            device(index, name, label, (volume, false), index + 7, &related)
        };

        if config.long_names() {
            return [
                speakers(b"Starship/Matisse HD Audio Controller Analog Stereo"),
                extra(2, b"fiio", b"FIIO K17 Analog Stereo", 45056),
                extra(3, b"hdmi", b"HDMI / DisplayPort 3 Digital Stereo", 45056),
                extra(4, b"spdif", b"Digital Audio (S/PDIF) Pro Output", 45056),
            ]
            .concat();
        }

        let label: &[u8] = if config.preview.is_some() {
            b"Speakers"
        } else {
            b"Speakers on the built-in studio audio interface"
        };

        let volume = if config.preview.is_some() {
            24904
        } else {
            45056
        };
        let usb = device(
            2,
            b"usb",
            b"Headphones",
            (volume, false),
            9,
            &string(b"usb-monitor"),
        );
        let mut outputs = [speakers(label), usb].concat();

        if config.device_list {
            let hdmi = device(
                3,
                b"hdmi",
                b"HDMI",
                (65536, false),
                12,
                &string(b"hdmi-monitor"),
            );
            let spdif = device(
                4,
                b"spdif",
                b"Digital Audio",
                (65536, false),
                13,
                &string(b"spdif-monitor"),
            );
            outputs.extend([hdmi, spdif].concat());
        }

        outputs
    }

    pub fn sources(&self) -> Vec<u8> {
        let config = &self.config;
        let monitor = device(
            8,
            b"monitor",
            b"Monitor",
            (65536, false),
            1,
            &string(b"analog"),
        );
        let source = |index: u32, name: &[u8], label: &[u8], volume: u32, muted: bool| {
            device(index, name, label, (volume, muted), u32::MAX, b"N")
        };

        if !config.microphone() {
            return vec![];
        }

        if config.dashboard && config.long_names() {
            let others = [
                (
                    11,
                    b"usb-mic".as_slice(),
                    b"Starship/Matisse HD Audio Controller Analog Stereo".as_slice(),
                ),
                (12, b"cam", b"Logitech BRIO Ultra HD Webcam Analog Stereo"),
                (13, b"line", b"Scarlett 2i2 USB Analog Stereo"),
            ];
            let mut all = [
                monitor,
                source(10, b"mic", b"RODE NT-USB Analog Stereo", 45056, self.muted),
            ]
            .concat();

            for (index, name, label) in others {
                all.extend(source(index, name, label, 45056, false));
            }

            return all;
        }

        let microphone = source(10, b"mic", b"Microphone", 65536, self.muted);
        let mut all = [monitor, microphone].concat();

        if config.dashboard && config.preview.as_deref() != Some("four-outputs") {
            let volume = if config.preview.is_some() {
                42599
            } else {
                45056
            };
            all.extend(source(11, b"usb-mic", b"USB microphone", volume, false));
        }

        all
    }

    pub fn sink_inputs(&self) -> Vec<u8> {
        [self.fixed_inputs(), self.apps.list_streams()].concat()
    }

    fn fixed_inputs(&self) -> Vec<u8> {
        match self.config.preview.as_deref() {
            _ if !self.config.dashboard => vec![],
            Some("silent") => vec![],
            Some(_) => [
                playback(
                    25,
                    "Firefox — Weekly design review in the browser".as_bytes(),
                    39322,
                    false,
                ),
                playback(26, b"Music", 27526, false),
            ]
            .concat(),
            None => playback(
                25,
                b"Journey video player playback stream",
                self.stream_volume,
                self.stream_muted,
            ),
        }
    }
}
