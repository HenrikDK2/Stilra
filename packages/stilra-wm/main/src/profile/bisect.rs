use crate::State;
use crate::config::ConfigState as _;
use std::{io, path::Path};
use stilra_sys::event::{Poll, Timer};
use wm_core::config::Config;
use wm_profile_report::compositor::Bisection;

pub(crate) struct Bisect {
    timer: Timer,
    restore: Option<(u64, Config)>,
}

impl Bisection for Bisect {
    fn new(poll: &Poll) -> io::Result<Self> {
        let timer = Timer::new()?;
        timer.watch(poll, super::BISECT_TIMER)?;

        Ok(Self {
            timer,
            restore: None,
        })
    }

    fn expire(&mut self, state: &mut State) -> io::Result<()> {
        // Shares its wake token with the capture window timer: not ours when unreadable.
        if self.timer.consume().is_err() {
            return Ok(());
        }

        self.restore(state)
    }

    fn restore(&mut self, state: &mut State) -> io::Result<()> {
        self.timer.set(0)?;

        if let Some((revision, original)) = self.restore.take()
            && revision == state.diagnostics.capture.revision
        {
            state.diagnostics.capture.force_software_cursor(false);
            state.reload(original);
            state.dirty = wm_core::damage::Damage::full(state.w, state.h);
        }

        Ok(())
    }

    fn apply(
        &mut self,
        case: &str,
        path: Option<&Path>,
        state: &mut State,
    ) -> io::Result<&'static str> {
        self.restore(state)?;

        if case == "renderer" || case == "cursor-plane" && !state.diagnostics.capture.cursor_plane()
        {
            return Ok("ok unavailable");
        }

        let load = || {
            wm_boot::config_source::read_config(path, state.seat.binding(), false)
                .map(|loaded| loaded.config)
                .map_err(|errors| io::Error::other(errors.join(" ")))
        };

        let original = load()?;
        let mut variant = load()?;

        match case {
            "blur" => variant.disable_profile_blur(),
            "animations" => variant.animations.enabled = false,
            "color" => {
                variant.color = Default::default();
                variant.peak_nits = None;
                variant.min_nits = None;
            }
            "scale" => {
                variant.scale_120 = Some(120);

                for output in &mut variant.named_outputs {
                    output.scale_120 = Some(120);
                }
            }
            "cursor-plane" => {}
            _ => return Err(io::Error::other("unknown bisect setting")),
        }

        self.timer.set(30_000_000_000)?;
        self.restore = Some((state.diagnostics.capture.revision, original));
        state
            .diagnostics
            .capture
            .force_software_cursor(case == "cursor-plane");
        state.reload(variant);
        state.dirty = wm_core::damage::Damage::full(state.w, state.h);
        Ok("ok")
    }
}
