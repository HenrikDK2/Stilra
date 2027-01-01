//! `State::new`: every field's initial value in one place.

use std::io;
use wm_capture_model::consent::Consent;
use wm_core_api::{damage::Damage, layout::Layout, pixels::PixelStorage};
use wm_desktop_model::focus::Desktop;
use wm_output::outputs::Output;
use wm_spawn::Programs;
use wm_state::{ArrangeHooks, State};
use wm_trace_model::Trace;

/// Init behaviour of the compositor.
pub trait InitState: Sized {
    fn new(
        size: (i32, i32),
        programs: Programs,
        trace: Trace,
        binding_mod: u32,
        layouts: Vec<Layout>,
        arranger: ArrangeHooks,
    ) -> io::Result<Self>;
}

impl InitState for State {
    fn new(
        size: (i32, i32),
        programs: Programs,
        trace: Trace,
        binding_mod: u32,
        layouts: Vec<Layout>,
        arranger: ArrangeHooks,
    ) -> io::Result<Self> {
        let (w, h) = size;
        let (keymap, keymap_size) = wm_input::keymap::sealed_us_keymap()?;
        Ok(Self {
            arranger,
            trace,
            diagnostics: Default::default(),
            surfaces: Vec::new(),
            model: Desktop::new(layouts, w, h),
            next_id: 1,
            focused: None,
            demand_focus: None,
            drag: None,
            scratch: Default::default(),
            cleanup: Default::default(),
            style: Default::default(),
            w,
            h,
            scale: wm_output::scale::Scale::ONE,
            outputs: vec![Output::new(1, w, h)],
            displays: Default::default(),
            hdr: Default::default(),
            clock: Default::default(),
            render: wm_state::Renderer::new()?,
            direct: Default::default(),
            views: Default::default(),
            frame: PixelStorage::default(),
            dirty: Damage::full(w, h),
            callbacks: Default::default(),
            overlays: wm_view_model::overlays::Overlays::new()?,
            shm: Default::default(),
            sync: wm_commit_model::sync::BufferSync::new()?,
            serial: 1,
            seat: crate::seat::new(keymap, keymap_size, binding_mod),
            pointer: Default::default(),
            ime: Default::default(),
            selection: Default::default(),
            shell: Default::default(),
            panel: Default::default(),
            x: Default::default(),
            capture: Default::default(),
            consent: Consent::new(wm_capture::policy::Policy::load(
                wm_seat_model::client::disconnected,
            )),
            session: wm_seat_model::session_state::SessionState::new(programs)?,
        })
    }
}
