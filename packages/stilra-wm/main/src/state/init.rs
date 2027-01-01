//! `State::new`: every field's initial value in one place.

use super::*;

/// Init behaviour of the compositor.
pub trait InitState: Sized {
    fn new(
        w: i32,
        h: i32,
        programs: Programs,
        trace: Trace,
        binding_mod: u32,
        layouts: Vec<Layout>,
    ) -> io::Result<Self>;
}

impl InitState for State {
    fn new(
        w: i32,
        h: i32,
        programs: Programs,
        trace: Trace,
        binding_mod: u32,
        layouts: Vec<Layout>,
    ) -> io::Result<Self> {
        let (keymap, keymap_size) = crate::input::sealed_us_keymap()?;
        Ok(Self {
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
            scale: crate::scale::Scale::ONE,
            outputs: vec![Output::new(1, w, h)],
            displays: Default::default(),
            hdr: Default::default(),
            clock: Default::default(),
            render: crate::render::Renderer::new()?,
            direct: Default::default(),
            views: Default::default(),
            frame: PixelStorage::default(),
            dirty: Damage::full(w, h),
            callbacks: Default::default(),
            overlays: wm_view_model::overlays::Overlays::new()?,
            shm: Default::default(),
            sync: crate::commit::sync::BufferSync::new()?,
            serial: 1,
            seat: crate::input::seat::new(keymap, keymap_size, binding_mod),
            pointer: Default::default(),
            ime: Default::default(),
            selection: Default::default(),
            shell: Default::default(),
            panel: Default::default(),
            x: Default::default(),
            capture: Default::default(),
            consent: crate::capture::consent::Consent::new(crate::capture::policy::Policy::load(
                crate::diagnostics::disconnected,
            )),
            session: crate::session::SessionState::new(programs)?,
        })
    }
}
