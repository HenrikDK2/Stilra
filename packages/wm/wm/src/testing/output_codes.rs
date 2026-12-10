//! What the HDR and capture cases read beyond [`Control`](super::Control): the presented
//! frame as output codes (10-bit PQ on an HDR output, 8-bit otherwise) exactly as the
//! headless dump writes it, a config reload, the control socket's text commands, and the
//! pointer drawn into HDR frames.

use super::{Control, Fixture};
use crate::backend;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// While set, HDR frames include the pointer, as `WM_TEST_FRAMES_CURSOR` does for a
/// session (a plane-less output: the light pass draws it).
static FRAMES_CURSOR: AtomicBool = AtomicBool::new(false);

pub(crate) fn frames_cursor() -> bool {
    FRAMES_CURSOR.load(Ordering::Relaxed)
}

/// One presented frame as output codes, `[red, green, blue]` per pixel, row major.
pub struct Codes {
    pub width: usize,
    pub height: usize,
    /// 1023 on an HDR output (PQ codes), 255 otherwise.
    pub maxval: u16,
    pub codes: Vec<[u16; 3]>,
}

impl Codes {
    pub fn rgb(&self, column: usize, row: usize) -> [u16; 3] {
        assert!(
            column < self.width && row < self.height,
            "pixel ({column}, {row}) outside frame {}x{}",
            self.width,
            self.height
        );

        self.codes[row * self.width + column]
    }

    /// The `[x, y, w, h]` area, row by row.
    pub fn area(&self, [x, y, w, h]: [usize; 4]) -> Vec<[u16; 3]> {
        (y..y + h)
            .flat_map(|row| (x..x + w).map(move |column| (column, row)))
            .map(|(column, row)| self.rgb(column, row))
            .collect()
    }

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
        let wide = maxval > 255;
        let sample = |index: usize| {
            if wide {
                u16::from_be_bytes([body[2 * index], body[2 * index + 1]])
            } else {
                u16::from(body[index])
            }
        };

        let codes = (0..width * height)
            .map(|pixel| [0, 1, 2].map(|channel| sample(pixel * 3 + channel)))
            .collect();

        Self {
            width,
            height,
            maxval: maxval as u16,
            codes,
        }
    }
}

impl Fixture {
    /// The latest presented frame through the product's headless dump (`stilra frame`).
    pub fn codes(&mut self) -> Codes {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
        let path = dir.join(format!("wm-fixture-frame-{}.ppm", std::process::id()));
        backend::headless::dump(&path, &mut self.state).expect("dump the presented frame");
        let bytes = std::fs::read(&path).expect("read the frame dump");
        let _ = std::fs::remove_file(&path);

        Codes::parse(&bytes)
    }

    /// Applies `config` (the full text) the way a saved config file is applied on the
    /// headless backend, then settles.
    pub fn reload(&mut self, config: &str) {
        let config = wm_core::config::Config::parse(config, self.state.binding_mod)
            .unwrap_or_else(|problems| panic!("reload config: {problems:?}"));
        self.state.reload(config);
        self.advance(Duration::ZERO);
    }

    /// Runs one control socket line (`report`, `hdr status`) and returns its reply text.
    pub fn command(&mut self, request: &str) -> Result<String, String> {
        let empty = wm_core::config::Config::parse("", self.state.binding_mod)
            .expect("parse the empty config");
        let mut options = backend::kms::Options::default();
        options
            .configure("headless", &empty)
            .expect("headless output options");
        let mut live = crate::ctl::Live::new(&mut self.state, &mut options, None, None);

        crate::ctl::run(&mut live, request)
    }

    /// Draws the pointer into HDR frames (`true`) or leaves it to the plane path.
    pub fn set_frames_cursor(&mut self, on: bool) {
        FRAMES_CURSOR.store(on, Ordering::Relaxed);
        self.state.dirty = crate::render::Damage::full(self.state.w, self.state.h);
        self.advance(Duration::ZERO);
    }
}
