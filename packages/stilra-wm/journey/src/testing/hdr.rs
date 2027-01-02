//! HDR hooks of the in-process compositor, as `run::run` wires them on a headless
//! session: the `hdr = auto` wake timer, the control-socket line protocol behind
//! `stilra hdr`, config reload from the user config file, the presented frame as output
//! codes, and the pointer drawn into HDR frames.

use super::Codes;
use super::Control;
use super::Fixture;
use wm::internals::config::ConfigState as _;
use wm_gpu_frame::dump::GpuDumpState;
use wm_gpu_scene::emulated::FRAMES_CURSOR;
use wm_input_ops::layouts::LayoutState as _;
use wm_state::State;

use std::io;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use stilra_sys::event::Poll;

/// The `hdr = auto` wake and the output options the control target switches.
pub(super) struct Hooks {
    wake: wm_backend_display::hdr_auto::Wake,
    options: wm_kms::plan::Options,
}

impl Hooks {
    pub(super) fn new(poll: &Poll, options: wm_kms::plan::Options) -> io::Result<Self> {
        Ok(Self {
            wake: wm_backend_display::hdr_auto::Wake::new(poll)?,
            options,
        })
    }

    pub(super) fn owns(token: u64) -> bool {
        token == wm_backend_display::hdr_auto::TOKEN
    }

    pub(super) fn fired(&mut self) -> io::Result<()> {
        self.wake.fired()
    }

    /// The product loop's `hdr.step` after every wakeup: runs the auto machines and
    /// arms the timer for the next hold end. No KMS devices on headless.
    pub(super) fn step(&mut self, state: &mut State, poll: &Poll) {
        self.wake.step(
            (
                &None,
                &mut None::<wm::internals::backend::kms::Session<'_>>,
                poll,
                &None,
            ),
            (&mut self.options, state),
        );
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
        let mut target = wm::internals::ctl::live::Live::new(
            &mut self.state,
            &mut self.hdr.options,
            None,
            Some(&path),
        );
        let reply = wm_ctl::run(&mut target, line).map_err(|refusal| refusal.0);
        self.after_wakeup()
            .expect("loop tail after a control request");

        reply
    }

    /// Re-reads [`Fixture::config_path`] the way a saved config reloads: a parse error
    /// keeps the running config and shows its banner. Returns the errors.
    pub fn reload_config(&mut self) -> Vec<String> {
        let s = &mut self.state;
        let path = Self::config_path();

        let errors = match wm_boot::config_source::read_config(Some(&path), s.seat.binding(), true)
        {
            Ok(loaded) => {
                s.configure_keyboard_layouts(loaded.keyboard)
                    .expect("keyboard layouts");
                s.reload(loaded.config);
                loaded.warnings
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
                    // Written out: `map` on an array is not inlined at this optimization level.
                    let code = |shift: u32| (word >> shift & 1023) as u16;
                    [code(20), code(10), code(0)]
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
        wm_backend_loop::headless::dump(&path, &mut self.state).expect("dump the presented frame");
        let bytes = std::fs::read(&path).expect("read the frame dump");
        let _ = std::fs::remove_file(&path);

        Codes::from_ppm(&bytes)
    }

    /// Draws the pointer into HDR frames (`true`) or leaves it to the plane path.
    pub fn set_frames_cursor(&mut self, on: bool) {
        FRAMES_CURSOR.store(on, Ordering::Relaxed);
        self.state.dirty = wm_core::damage::Damage::full(self.state.w, self.state.h);
        self.advance(Duration::ZERO);
    }
}
