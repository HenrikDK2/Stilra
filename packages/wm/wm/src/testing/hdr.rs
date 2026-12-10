//! HDR hooks of the in-process compositor, as `run::run` wires them on a headless
//! session: the `hdr = auto` wake timer, the control-socket line protocol behind
//! `stilra hdr`, config reload from the user config file, and the encoded PQ frame.

use super::Fixture;
use crate::{
    backend::kms::{self, hdr_auto},
    config, ctl,
    state::State,
};

use std::{io, path::PathBuf};
use stilra_sys::event::Poll;

/// The `hdr = auto` wake and the output options the control target switches.
pub(super) struct Hooks {
    wake: hdr_auto::Wake,
    options: kms::Options,
}

impl Hooks {
    pub(super) fn new(poll: &Poll, options: kms::Options) -> io::Result<Self> {
        Ok(Self {
            wake: hdr_auto::Wake::new(poll)?,
            options,
        })
    }

    pub(super) fn owns(token: u64) -> bool {
        token == hdr_auto::TOKEN
    }

    pub(super) fn fired(&mut self) -> io::Result<()> {
        self.wake.fired()
    }

    /// The product loop's `hdr.step` after every wakeup: runs the auto machines and
    /// arms the timer for the next hold end. No KMS devices on headless.
    pub(super) fn step(&mut self, state: &mut State, poll: &Poll) {
        self.wake
            .step((&None, &mut None, poll, &None), (&mut self.options, state));
    }
}

/// One presented HDR frame as the 10-bit codes the output encodes (PQ, BT.2020).
pub struct Codes {
    pub width: usize,
    pub height: usize,
    /// `[red, green, blue]` per pixel, row-major, each 0..=1023.
    pub rgb: Vec<[u16; 3]>,
}

impl Codes {
    /// The codes at `(column, row)`.
    pub fn at(&self, column: usize, row: usize) -> [u16; 3] {
        assert!(
            column < self.width && row < self.height,
            "pixel ({column}, {row}) outside frame"
        );

        self.rgb[row * self.width + column]
    }
}

impl Fixture {
    /// `$XDG_CONFIG_HOME/stilra/config`: the file [`Fixture::reload_config`] reads.
    pub fn config_path() -> PathBuf {
        let home = std::env::var_os("XDG_CONFIG_HOME").expect("XDG_CONFIG_HOME is set");

        PathBuf::from(home).join("stilra/config")
    }

    /// One request line on the control socket (`hdr status`, `report`), answered by the
    /// product's handler, then the loop tail runs as after a socket wakeup.
    pub fn ctl(&mut self, line: &str) -> Result<String, String> {
        let path = Self::config_path();
        let mut target = ctl::Live::new(&mut self.state, &mut self.hdr.options, None, Some(&path));
        let reply = ctl::run(&mut target, line);
        self.after_wakeup()
            .expect("loop tail after a control request");

        reply
    }

    /// Re-reads [`Fixture::config_path`] the way a saved config reloads: a parse error
    /// keeps the running config and shows its banner. Returns the errors.
    pub fn reload_config(&mut self) -> Vec<String> {
        let s = &mut self.state;
        let path = Self::config_path();

        let errors = match config::read_config(Some(&path), s.binding_mod, true) {
            Ok(loaded) => {
                s.configure_keyboard_layouts(loaded.keyboard)
                    .expect("keyboard layouts");
                s.reload(loaded.config);
                Vec::new()
            }
            Err(errors) => errors,
        };

        s.show_errors(&errors).expect("config banner");
        self.after_wakeup().expect("loop tail after a reload");

        errors
    }

    /// Whether the output signals HDR (its frames are PQ codes).
    pub fn signals_hdr(&self) -> bool {
        self.state.output_color.is_some()
    }

    /// The latest presented HDR frame as output codes, read back from the GPU; panics
    /// in SDR mode or without a GPU frame (the Vulkan renderer keeps the PQ frame).
    pub fn codes(&mut self) -> Codes {
        assert!(self.signals_hdr(), "the output signals SDR");
        let (width, height) = (self.state.w as usize, self.state.h as usize);
        let bytes = self
            .state
            .dump_gpu()
            .expect("read back the GPU frame")
            .expect("the Vulkan renderer holds the PQ frame");
        let rgb: Vec<[u16; 3]> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| {
                let word = u32::from_le_bytes(*word);
                [20, 10, 0].map(|shift| ((word >> shift) & 1023) as u16)
            })
            .collect();
        assert_eq!(rgb.len(), width * height, "frame size");

        Codes { width, height, rgb }
    }
}
