//! HDR hooks of the in-process compositor, as `run::run` wires them on a headless
//! session: the `hdr = auto` wake timer, the control-socket line protocol behind
//! `stilra hdr`, config reload from the user config file, the presented frame as output
//! codes, and the pointer drawn into HDR frames.

use super::{Control, Fixture};
use crate::{
    backend::{
        self,
        kms::{self, hdr_auto},
    },
    config, ctl,
    state::State,
};

use std::{
    io,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use stilra_sys::event::Poll;

/// While set, HDR frames include the pointer, as `WM_TEST_FRAMES_CURSOR` does for a
/// session (a plane-less output: the light pass draws it).
static FRAMES_CURSOR: AtomicBool = AtomicBool::new(false);

pub(crate) fn frames_cursor() -> bool {
    FRAMES_CURSOR.load(Ordering::Relaxed)
}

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

/// One presented frame as the codes the output encodes: 10-bit PQ (BT.2020) on an HDR
/// output, 8-bit otherwise.
pub struct Codes {
    pub width: usize,
    pub height: usize,
    /// 1023 on an HDR output (PQ codes), 255 otherwise.
    pub maxval: u16,
    /// `[red, green, blue]` per pixel, row-major.
    pub rgb: Vec<[u16; 3]>,
}

impl Codes {
    /// The codes at `(column, row)`.
    pub fn at(&self, column: usize, row: usize) -> [u16; 3] {
        assert!(
            column < self.width && row < self.height,
            "pixel ({column}, {row}) outside frame {}x{}",
            self.width,
            self.height
        );

        self.rgb[row * self.width + column]
    }

    /// The `[x, y, w, h]` area, row by row.
    pub fn area(&self, [x, y, w, h]: [usize; 4]) -> Vec<[u16; 3]> {
        (y..y + h)
            .flat_map(|row| (x..x + w).map(move |column| (column, row)))
            .map(|(column, row)| self.at(column, row))
            .collect()
    }

    /// A headless dump (`P6`, 8- or 16-bit samples).
    fn parse(bytes: &[u8]) -> Self {
        let mut fields = Vec::new();
        let mut at = 0;

        while fields.len() < 4 {
            while bytes[at].is_ascii_whitespace() {
                at += 1;
            }

            let start = at;

            while !bytes[at].is_ascii_whitespace() {
                at += 1;
            }

            fields.push(std::str::from_utf8(&bytes[start..at]).expect("PPM header"));
        }

        assert_eq!(fields[0], "P6", "headless dump format");
        let number = |index: usize| fields[index].parse::<usize>().expect("PPM number");
        let (width, height, maxval) = (number(1), number(2), number(3));
        let body = &bytes[at + 1..];
        let sample = |index: usize| {
            if maxval > 255 {
                u16::from_be_bytes([body[2 * index], body[2 * index + 1]])
            } else {
                u16::from(body[index])
            }
        };

        let rgb = (0..width * height)
            .map(|pixel| [0, 1, 2].map(|channel| sample(pixel * 3 + channel)))
            .collect();

        Self {
            width,
            height,
            maxval: maxval as u16,
            rgb,
        }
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
        let reply = ctl::run(&mut target, line).map_err(|refusal| refusal.0);
        self.after_wakeup()
            .expect("loop tail after a control request");

        reply
    }

    /// Re-reads [`Fixture::config_path`] the way a saved config reloads: a parse error
    /// keeps the running config and shows its banner. Returns the errors.
    pub fn reload_config(&mut self) -> Vec<String> {
        let s = &mut self.state;
        let path = Self::config_path();

        let errors = match config::read_config(Some(&path), s.seat.binding(), true) {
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
        self.state.render.output_color.is_some()
    }

    /// The latest presented frame as output codes. On HDR with the Vulkan renderer this
    /// reads the PQ frame back from the GPU directly; otherwise it goes through the
    /// product's headless dump (`stilra frame`), which composes the same codes.
    pub fn codes(&mut self) -> Codes {
        let (width, height) = (self.state.w as usize, self.state.h as usize);

        if self.signals_hdr()
            && let Some(bytes) = self.state.dump_gpu().expect("read back the GPU frame")
        {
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

            return Codes {
                width,
                height,
                maxval: 1023,
                rgb,
            };
        }

        let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
        let path = dir.join(format!("wm-fixture-frame-{}.ppm", std::process::id()));
        backend::headless::dump(&path, &mut self.state).expect("dump the presented frame");
        let bytes = std::fs::read(&path).expect("read the frame dump");
        let _ = std::fs::remove_file(&path);

        Codes::parse(&bytes)
    }

    /// Draws the pointer into HDR frames (`true`) or leaves it to the plane path.
    pub fn set_frames_cursor(&mut self, on: bool) {
        FRAMES_CURSOR.store(on, Ordering::Relaxed);
        self.state.dirty = crate::render::Damage::full(self.state.w, self.state.h);
        self.advance(Duration::ZERO);
    }
}
